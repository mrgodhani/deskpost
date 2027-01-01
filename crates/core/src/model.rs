//! The contract shared by the store, the mail engine, the AI adapters and the
//! interface. JSON is camelCase; `src/lib/types.ts` mirrors this file.
//! Times are Unix milliseconds in UTC. Secrets never appear in these types,
//! except in `Secret`, which cannot be serialised and hides itself in logs.

use serde::{Deserialize, Serialize};

pub type AccountId = String;
pub type CategoryId = String;
pub type ThreadId = i64;
pub type MessageId = i64;
pub type Millis = i64;

/// A password or API key held in memory. Deliberately not `Serialize`.
#[derive(Clone, Deserialize)]
#[serde(transparent)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

// ---------- Accounts ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MailProvider {
    Gmail,
    Icloud,
    Yahoo,
    Aol,
    Fastmail,
    Proton,
    Zoho,
    Gmx,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TlsMode {
    /// TLS from the first byte (993, 465).
    Implicit,
    /// Upgrade required; never falls back to plain text (587, 143).
    Starttls,
    /// STARTTLS to a loopback bridge with a self-signed certificate. Only
    /// accepted for 127.0.0.1, ::1 and localhost.
    Loopback,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerConfig {
    pub host: String,
    pub port: u16,
    pub tls: TlsMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: AccountId,
    pub provider: MailProvider,
    pub email: String,
    pub display_name: String,
    pub username: String,
    pub imap: ServerConfig,
    pub smtp: ServerConfig,
    pub signature: String,
    /// Off by default. When on, new mail in this account may be sent to
    /// `ai_auto_sort_provider` for sorting without a per-message prompt.
    pub ai_auto_sort: bool,
    /// The provider the user agreed to. No other one ever takes its place.
    pub ai_auto_sort_provider: Option<AiProvider>,
    pub created_at: Millis,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountInput {
    pub provider: MailProvider,
    pub email: String,
    pub display_name: String,
    pub username: String,
    pub password: Secret,
    pub imap: ServerConfig,
    pub smtp: ServerConfig,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AccountPatch {
    pub display_name: Option<String>,
    pub signature: Option<String>,
    pub ai_auto_sort: Option<bool>,
    /// Required when `ai_auto_sort` is switched on.
    pub ai_auto_sort_provider: Option<AiProvider>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderPreset {
    pub provider: MailProvider,
    pub name: String,
    pub imap: Option<ServerConfig>,
    pub smtp: Option<ServerConfig>,
    /// A few plain sentences: what the user needs before connecting.
    pub instructions: String,
    /// Where the password for this app is made, if the provider has a page for it.
    pub password_page: Option<PasswordPage>,
    pub help_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PasswordPage {
    /// What the provider calls it, as in "Open Apple Account".
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionReport {
    pub imap: CheckResult,
    pub smtp: CheckResult,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    pub ok: bool,
    /// What happened and what to do next. Never contains a secret.
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncPhase {
    Idle,
    Syncing,
    Offline,
    Error,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncState {
    pub account_id: AccountId,
    pub phase: SyncPhase,
    pub last_success: Option<Millis>,
    pub message: Option<String>,
}

// ---------- Mail ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FolderRole {
    Inbox,
    Archive,
    Sent,
    Drafts,
    Trash,
    Junk,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Address {
    pub name: Option<String>,
    pub email: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: i64,
    pub filename: String,
    pub mime_type: String,
    pub size: i64,
    pub inline: bool,
}

/// Why a thread is in its category, in a form a person can read.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SortReason {
    pub source: SortSource,
    /// Reads after "In Clients because ...", for example
    /// "you have written to this sender 14 times".
    pub text: String,
    pub rule_id: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortSource {
    /// Set by the user. Never overridden by a rule or by AI.
    You,
    Rule,
    Builtin,
    Ai,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSummary {
    pub id: ThreadId,
    pub account_id: AccountId,
    pub subject: String,
    pub participants: Vec<Address>,
    pub snippet: String,
    pub last_date: Millis,
    pub message_count: u32,
    pub unread: bool,
    pub favourite: bool,
    pub has_attachments: bool,
    pub category_id: Option<CategoryId>,
    pub reason: Option<SortReason>,
    pub snoozed_until: Option<Millis>,
    pub can: ThreadCan,
}

/// What would change something if it were done to this thread alone. It depends
/// on where its messages are, which no folder's name tells. Not listed is what
/// can always be done: moving to Trash, marking and choosing a category. Only
/// "mark as unread" does nothing where the user wrote all of it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadCan {
    pub archive: bool,
    pub move_to_inbox: bool,
    pub junk: bool,
    pub snooze: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: MessageId,
    pub thread_id: ThreadId,
    pub from: Address,
    /// Where answers should go. Empty when the sender did not say.
    pub reply_to: Vec<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub date: Millis,
    pub subject: String,
    pub text: String,
    pub has_html: bool,
    pub unread: bool,
    pub attachments: Vec<Attachment>,
    pub can_unsubscribe: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadDetail {
    pub summary: ThreadSummary,
    pub messages: Vec<Message>,
}

/// Sanitised HTML for a sandboxed, script-free frame.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SafeHtml {
    pub html: String,
    pub blocked_remote: u32,
    /// The addresses of the remote images, blocked or not. A position in this
    /// list is the index used in `{asset_base}/remote/{message}/{index}`.
    #[serde(skip)]
    pub remote: Vec<String>,
}

/// Where the interface finds a message's formatted content.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageFrame {
    pub url: Option<String>,
    /// Used by the sample mailbox only.
    pub html: Option<String>,
    pub blocked_remote: u32,
}

/// The database file, for the user to find and judge.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataInfo {
    pub path: String,
    pub bytes: u64,
    pub version: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UnsubscribeOutcome {
    /// The sender accepted the request.
    Done,
    /// A web page was opened, where the user finishes.
    Opened,
    /// A message to the sender was prepared, for the user to send.
    Draft,
}

/// A message as the mail engine hands it to the store.
#[derive(Debug, Clone)]
pub struct IncomingMessage {
    pub account_id: AccountId,
    pub folder: String,
    pub uid: u32,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub from: Address,
    pub reply_to: Vec<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub subject: String,
    pub date: Millis,
    pub text: String,
    /// Raw, unsanitised HTML. Sanitise on every read, never before storage.
    pub html: Option<String>,
    pub seen: bool,
    pub flagged: bool,
    pub list_id: Option<String>,
    pub list_unsubscribe: Option<String>,
    pub list_unsubscribe_post: bool,
    pub attachments: Vec<IncomingAttachment>,
}

#[derive(Debug, Clone)]
pub struct IncomingAttachment {
    pub filename: String,
    pub mime_type: String,
    pub content_id: Option<String>,
    pub inline: bool,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum View {
    Inbox,
    Favourites,
    Snoozed,
    Sent,
    Archive,
    Trash,
    Junk,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadQuery {
    pub view: View,
    pub account_id: Option<AccountId>,
    pub category_id: Option<CategoryId>,
    pub search: Option<String>,
    pub unread_only: bool,
    pub cursor: Option<String>,
    pub limit: u32,
}

/// A list as a whole: a query without the page.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadList {
    pub view: View,
    pub account_id: Option<AccountId>,
    pub category_id: Option<CategoryId>,
    pub search: Option<String>,
    pub unread_only: bool,
}

impl ThreadQuery {
    /// The list that this is a page of.
    pub fn list(&self) -> ThreadList {
        ThreadList {
            view: self.view,
            account_id: self.account_id.clone(),
            category_id: self.category_id.clone(),
            search: self.search.clone(),
            unread_only: self.unread_only,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadPage {
    pub items: Vec<ThreadSummary>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub inbox_unread: u32,
    pub favourites: u32,
    pub snoozed: u32,
    pub drafts: u32,
    /// Unread inbox threads per category id.
    pub categories: std::collections::BTreeMap<CategoryId, u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ThreadAction {
    MarkRead,
    MarkUnread,
    Favourite,
    Unfavourite,
    Archive,
    /// Moves to Trash. Permanent deletion is `DeleteForever`, from Trash only.
    Delete,
    DeleteForever,
    Junk,
    MoveToInbox,
    Snooze {
        until: Millis,
    },
    Unsnooze,
    /// `learn` also sorts future mail from the same sender this way.
    Categorize {
        category_id: Option<CategoryId>,
        learn: bool,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    /// Absent when the action cannot be undone.
    pub undo_token: Option<String>,
    /// The threads it changed. For the others there was nothing to do.
    pub changed: Vec<ThreadId>,
}

// ---------- Sorting ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: CategoryId,
    pub name: String,
    /// Key into the interface palette: violet, blue, teal, green, amber,
    /// orange, rose or slate.
    pub color: String,
    /// Plain-language description, also given to the AI when it sorts.
    pub description: String,
    pub position: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuleField {
    Sender,
    SenderDomain,
    Recipient,
    Subject,
    Body,
    ListId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuleOp {
    Is,
    Contains,
    StartsWith,
    EndsWith,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    /// 0 when creating.
    pub id: i64,
    pub field: RuleField,
    pub op: RuleOp,
    pub value: String,
    pub category_id: CategoryId,
    pub enabled: bool,
    pub position: i32,
}

// ---------- Writing ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    /// 0 when creating.
    pub id: i64,
    pub account_id: AccountId,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub bcc: Vec<Address>,
    pub subject: String,
    pub body: String,
    /// The message being answered or forwarded.
    pub source_message_id: Option<MessageId>,
    pub kind: DraftKind,
    pub attachments: Vec<DraftAttachment>,
    pub updated_at: Millis,
    /// The name of the agent that wrote it, as it was then. Only an agent's
    /// own tool sets it: a save from the window keeps what is stored, whatever
    /// it says here.
    #[serde(default)]
    pub written_by: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DraftKind {
    New,
    Reply,
    ReplyAll,
    Forward,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftAttachment {
    pub path: String,
    pub filename: String,
    pub size: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutboxStatus {
    Waiting,
    Sending,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutboxItem {
    pub id: i64,
    pub draft: Draft,
    pub send_at: Millis,
    pub status: OutboxStatus,
    pub error: Option<String>,
}

// ---------- AI ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiProvider {
    Openai,
    Anthropic,
    Gemini,
    Openrouter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AiTask {
    Summarize,
    DraftReply,
    /// A new message, which has no conversation yet.
    DraftMessage,
    Categorize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiProviderSettings {
    pub provider: AiProvider,
    pub fast_model: String,
    pub writing_model: String,
    /// The user confirmed this provider's conditions for the present key. No
    /// mail is sent before that. An older confirmation covered Gemini's billing
    /// alone, so it is not read.
    #[serde(default)]
    pub conditions_confirmed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiProviderState {
    pub settings: AiProviderSettings,
    pub name: String,
    pub has_key: bool,
    pub ready: bool,
    pub blocked_reason: Option<String>,
    /// What the user has to confirm about their account before any mail is
    /// sent, because Deskpost cannot see it.
    pub conditions: Vec<String>,
    pub conditions_url: String,
    /// How long the provider may keep a request.
    pub retention: String,
    /// Privacy controls Deskpost sets on every request, in plain words.
    pub enforced: Vec<String>,
    /// What Deskpost cannot control or see, in plain words.
    pub limits: Vec<String>,
    pub policy_url: String,
    pub keys_url: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiAsk {
    pub task: AiTask,
    pub thread_id: ThreadId,
    /// The user's own instruction for a draft.
    pub instruction: Option<String>,
    pub provider: Option<AiProvider>,
}

/// Asks for the text of a new message. It answers nothing, so no stored mail
/// goes with it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMessageAsk {
    /// The sender, whose name is given and whose log entry this becomes.
    pub account_id: AccountId,
    /// Only the names are sent, never the addresses.
    pub to: Vec<Address>,
    pub subject: String,
    /// What the message should say, in the user's own words.
    pub instruction: String,
    /// Whether a signature stands in the message. Only the composer knows: a
    /// message opened from a link has none, whatever the account says.
    pub signed: bool,
    pub provider: Option<AiProvider>,
}

/// A kind of detail that is replaced before a request is built. The preview
/// lists them in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HiddenKind {
    Email,
    Phone,
    Card,
    BankAccount,
    IdentityNumber,
    BirthDate,
    Password,
    Key,
    SignInCode,
    /// The part of a link that can give access.
    Link,
}

/// How many different details of one kind were replaced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hidden {
    pub kind: HiddenKind,
    pub count: u32,
}

/// Exactly what will be sent. Nothing is sent until `ai_run` receives the
/// token, and the bytes sent are the bytes described here.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiPreview {
    pub token: String,
    pub task: AiTask,
    pub provider: AiProvider,
    pub provider_name: String,
    pub host: String,
    pub model: String,
    pub message_count: u32,
    pub word_count: u32,
    /// What was replaced. A kind that was not found is left out.
    pub hidden: Vec<Hidden>,
    /// The complete text of the request, for the user to read.
    pub payload: String,
    pub estimated_input_tokens: u32,
    /// None when the price of the chosen model is not known.
    pub estimated_cost_usd: Option<f64>,
    pub retention: String,
    pub expires_at: Millis,
}

#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AiResult {
    Text {
        text: String,
    },
    Category {
        category_id: Option<CategoryId>,
        reason: String,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiLogEntry {
    pub id: i64,
    pub at: Millis,
    pub provider: AiProvider,
    pub model: String,
    pub task: AiTask,
    pub thread_subject: String,
    pub automatic: bool,
    pub payload: String,
    pub input_tokens: Option<u32>,
    pub output_tokens: Option<u32>,
    pub ok: bool,
    pub error: Option<String>,
}

// ---------- Agents ----------

pub type AgentId = i64;

/// What an agent may do in one account. Each level includes the ones before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentLevel {
    None,
    Read,
    Organise,
    Draft,
}

/// An AI program on this computer that the user added. The name is the one the
/// user gave it, never one the program reports about itself.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Agent {
    pub id: AgentId,
    pub name: String,
    /// Switched off by the user. Its levels stay for when it is allowed again.
    pub paused: bool,
    pub created_at: Millis,
    /// The time of its last accepted call.
    pub last_used_at: Option<Millis>,
    /// The accounts the user agreed to for this agent, also when the level is
    /// back at `None`. In every other account it has no access, and the first
    /// level there needs the user's consent.
    pub access: Vec<AgentAccess>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentAccess {
    pub account_id: AccountId,
    pub level: AgentLevel,
}

/// The key an agent shows to be let in. It is handed out once, by what makes
/// it, and only its SHA-256 is stored. It hides itself in logs.
#[derive(Clone, Serialize)]
#[serde(transparent)]
pub struct AgentKey(pub String);

impl std::fmt::Debug for AgentKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AgentKey(***)")
    }
}

/// A new agent with its key. The key is not handed out again.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddedAgent {
    pub agent: Agent,
    pub key: AgentKey,
}

/// What the settings are told about agent access as a whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentsState {
    /// Whether this package of Deskpost offers agent access. Where it does
    /// not, the switch is refused and nothing ever listens.
    pub offered: bool,
    /// The stored switch "Allow agents to connect".
    pub allowed: bool,
    /// The full path of the helper that an agent starts, for the command the
    /// user copies. Absent where agent access is not offered, and where the
    /// helper is not beside the app, as in a build that did not make it.
    pub helper: Option<String>,
    /// How many connections and calls were refused for want of a valid key
    /// since Deskpost started.
    pub refused: u32,
    /// Whether an agent can connect now. The switch can be on while nothing
    /// listens: after a start at which the listening failed, with a damaged
    /// mail file, or while Deskpost restarts or closes.
    pub listening: bool,
    /// Why nothing listens although the switch is on, in words for the user.
    /// Absent while it is off, and while something listens.
    pub not_listening: Option<String>,
    /// What the mail window says of agents until the list is opened.
    pub news: AgentNews,
    /// Every agent waits for the user to open the list of what agents did:
    /// more of its entries are new since it was last opened than it keeps.
    /// Those can be searches, drafts and refusals, which are no `news`, so
    /// the mail window is told of the wait by itself.
    pub wait_for_review: bool,
}

/// What agents read and changed since the user last opened the list of what
/// they did, in conversations. A conversation counts once however often it
/// was read, and once however often it was changed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentNews {
    /// How many agents read or changed anything.
    pub agents: u32,
    /// The name that agent had then, when it is one.
    pub name: Option<String>,
    pub read: u32,
    pub changed: u32,
}

/// An agent as the settings list it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatus {
    #[serde(flatten)]
    pub agent: Agent,
    /// A connection with its key is open now.
    pub in_use: bool,
    /// Why a limit would refuse the largest change one call can ask for now,
    /// if it would: until a time, or until the user has looked at the list of
    /// what agents did. A smaller change may still pass, and it can still
    /// read unless `work_stopped`.
    pub changes_stopped: Option<AgentStop>,
    /// None of its searches, reads, changes and drafts is accepted until the
    /// user opens the list of what agents did: more of its entries are new
    /// since it was last opened than it keeps. Then
    /// `changes_stopped` says the same of its changes.
    pub work_stopped: bool,
}

/// The tools whose calls are listed. `accounts` and `categories` are not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentTool {
    Search,
    Read,
    Change,
    Undo,
    WriteDraft,
    ChangeDraft,
}

/// Why a limit does not accept an agent's work now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AgentStop {
    /// It did as much as 10 minutes allow. `at` is when this much is accepted
    /// again.
    Until { at: Millis },
    /// It changed as much as is allowed before the user has looked at the list
    /// of what agents did, or that list holds more entries the user has not
    /// seen than it keeps.
    Review,
}

/// What counts towards an agent's limits: the last 10 minutes, and the
/// conversations changed since the user last opened the list of what agents
/// did. Clearing that list changes none of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCounts {
    pub searches: u32,
    pub reads: u32,
    pub changes: u32,
    pub drafts: u32,
    pub changes_since_review: u32,
}

/// Where an agent's search looks. Without one it looks at all mail except
/// Trash and Junk. Junk is never searched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentPlace {
    Inbox,
    Snoozed,
    Sent,
    Archive,
    Trash,
}

/// What narrows an agent's search besides its words. An entry of the list of
/// what agents did keeps them as JSON.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSearchFilters {
    pub place: Option<AgentPlace>,
    pub category_id: Option<CategoryId>,
    /// Only unread conversations, or only those that are read.
    pub unread: Option<bool>,
    /// Conversations whose last message is from this time or later.
    pub after: Option<Millis>,
    /// Conversations whose last message is from before this time.
    pub before: Option<Millis>,
}

/// A search as an agent asks for it.
#[derive(Debug, Clone, Default)]
pub struct AgentSearch {
    /// Words and the search field's operators. Every word matches whole words
    /// only.
    pub query: String,
    /// One account, or every account the agent may read.
    pub account_id: Option<AccountId>,
    pub filters: AgentSearchFilters,
    /// 25 conversations when absent, 50 at most.
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}

/// A conversation an agent's search found, as far as the store tells it.
/// Nothing in it is replaced yet, so none of it is handed over as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentFound {
    pub id: ThreadId,
    pub account_id: AccountId,
    pub subject: String,
    /// Who wrote the newest message it shows.
    pub from: Address,
    pub last_date: Millis,
    /// The name of its category.
    pub category: Option<String>,
    /// How many files its messages carry, not counting pictures in the text.
    pub attachments: u32,
    /// The start of the newest message's text, to make a snippet from once
    /// its details are replaced. Never the stored snippet, which was cut
    /// from the text as it came.
    pub text: String,
    /// Whether the message's text goes on after `text`.
    pub text_cut: bool,
}

/// A page of what an agent's search found, newest first. It is listed already:
/// `call` is what `finish_agent_log` takes before the answer leaves.
#[derive(Debug, Clone)]
pub struct AgentSearchPage {
    pub call: i64,
    /// The accounts that were looked in. Each has an entry in the list.
    pub accounts: Vec<AccountId>,
    pub items: Vec<AgentFound>,
    pub next_cursor: Option<String>,
}

/// A conversation as an agent's read gets it from the store, with nothing
/// replaced yet. It is listed already: `call` is what `finish_agent_log`
/// takes before the answer leaves.
#[derive(Debug, Clone)]
pub struct AgentConversation {
    pub call: i64,
    /// The messages it shows, oldest first. Its stored snippet is not for
    /// agents.
    pub thread: ThreadDetail,
    /// The name of its category.
    pub category: Option<String>,
}

#[derive(Debug, Clone)]
pub enum AgentReading {
    Read(Box<AgentConversation>),
    Refused(AgentRefusal),
}

/// Why the store did not do what an agent asked for. Nothing was counted or
/// listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentRefused {
    /// The agent may not do this in the account it named, or in any account.
    /// An account that does not exist is answered the same.
    Access,
    /// More than 24 words, a word of more than 100 characters, or more than
    /// 4,096 characters in all. Nothing of a search is dropped without saying
    /// so, and a query that is refused is not kept.
    QueryTooLong,
    /// A limit.
    Stopped(AgentStop),
    /// A conversation the call names is not available to the agent: it does
    /// not exist, is in an account without access, is in Junk, lets someone
    /// in or was not looked at yet, or its id is from before this mailbox was
    /// erased. One answer for all of them, so that guessing ids tells nothing.
    Conversation,
    /// A change names no conversation, or more than 50.
    TooMany,
    /// The category of a change does not exist.
    Category,
    /// The time of a snooze has passed.
    SnoozePassed,
    /// None of the conversations to snooze is in the inbox.
    NotInInbox,
    /// The agent made no change with this id that is still listed.
    Change,
    /// The change is more than 24 hours old.
    TooOld,
    /// Nothing of the change can be put back: it was undone already, changed
    /// nothing, or every conversation of it has changed again since. For an
    /// agent also when what is left of it is out of its reach.
    NothingToPutBack,
    /// The conversation to answer is in another account than the draft. Said
    /// only of a conversation the agent may read.
    OtherAccount,
    /// An agent writes no forward.
    Forward,
    /// A reply names no conversation to answer.
    NoSource,
    /// A new message names a conversation.
    NewWithSource,
    /// Recipients or a subject for a reply. Deskpost works them out.
    ReplyFields,
    /// The agent wrote no draft with this id that is still there: it does not
    /// exist, was sent or deleted, is the user's own or another agent's, or
    /// its id is from before this mailbox was erased. One answer for all.
    Draft,
    /// The user has had the draft in the composer. It is the user's now.
    Opened,
    /// The draft is not as the agent last got it.
    DraftChanged,
}

/// What an agent may do to conversations. There is no way to say more with it:
/// nothing is deleted for good, nothing goes to Junk, and putting mail in a
/// category never sorts future mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentAction {
    MarkRead,
    MarkUnread,
    Favourite,
    Unfavourite,
    Archive,
    MoveToInbox,
    /// Moves to Trash.
    Trash,
    Snooze {
        until: Millis,
    },
    Unsnooze,
    /// Puts in a category that exists.
    Categorize {
        category_id: CategoryId,
    },
}

/// A change as an agent asks for it.
#[derive(Debug, Clone)]
pub struct AgentChange {
    /// The mark of the mailbox that the ids of the conversations carry.
    pub mark: String,
    /// 1 to 50 conversations.
    pub threads: Vec<ThreadId>,
    pub action: AgentAction,
}

/// That the store did not do what an agent asked for, and the accounts to
/// list the refusal under: those of the call that the agent may use. When
/// there is none, it is listed once, under no account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRefusal {
    pub why: AgentRefused,
    pub accounts: Vec<AccountId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentChanged {
    /// It is listed already. `change` is what undoes it, `threads` are the
    /// conversations that changed; the others were as asked for before.
    Changed {
        change: i64,
        threads: Vec<ThreadId>,
    },
    Refused(AgentRefusal),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentUndo {
    /// How many conversations were put back. Those whose same property was
    /// changed again since were left as they are.
    PutBack {
        count: u32,
    },
    Refused(AgentRefusal),
}

/// A draft as an agent asks for it. There is no way to say Bcc or a file
/// with it.
#[derive(Debug, Clone)]
pub struct AgentNewDraft {
    /// The mark of the mailbox that the id of the conversation carries.
    pub mark: String,
    pub account_id: AccountId,
    /// A new message, a reply or a reply to all. A forward is refused.
    pub kind: DraftKind,
    /// The conversation a reply answers: its last message.
    pub thread: Option<ThreadId>,
    /// For a new message only, as are `cc` and `subject`. A reply goes to
    /// whom the composer would choose.
    pub to: Option<Vec<Address>>,
    pub cc: Option<Vec<Address>>,
    pub subject: Option<String>,
    /// The text without a signature, which is added.
    pub body: String,
}

/// What an agent wants different in a draft it wrote. What is absent stays.
#[derive(Debug, Clone, Default)]
pub struct AgentDraftChange {
    /// The mark of the mailbox that the id of the draft carries.
    pub mark: String,
    pub draft: i64,
    /// The version the agent was last given for this draft.
    pub version: i64,
    /// For a new message only, as are `cc` and `subject`.
    pub to: Option<Vec<Address>>,
    pub cc: Option<Vec<Address>>,
    pub subject: Option<String>,
    /// The whole text without a signature, which is added.
    pub body: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentDrafted {
    /// It is listed already. `version` is what the next change of this draft
    /// has to name.
    Saved {
        call: i64,
        draft: i64,
        version: i64,
    },
    Refused(AgentRefusal),
}

/// An account an agent may use, as the agent is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentAccount {
    pub account_id: AccountId,
    pub email: String,
    /// `Read` or more.
    pub level: AgentLevel,
}

/// What an agent asked to be told, or why not. Neither is listed.
#[derive(Debug, Clone)]
pub enum AgentListed<T> {
    Listed(T),
    Refused(AgentRefused),
}

#[derive(Debug, Clone)]
pub enum AgentSearched {
    Found(AgentSearchPage),
    Refused(AgentRefusal),
}

/// What a call did in one account, to be listed.
#[derive(Debug, Clone, Default)]
pub struct NewAgentLogEntry {
    pub account_id: AccountId,
    /// The conversations found, read, changed or answered, all in this account.
    pub threads: Vec<ThreadId>,
    /// The words of a search.
    pub query: Option<String>,
    /// The filters of a search, as JSON.
    pub filters: Option<String>,
    pub change: Option<ThreadAction>,
    /// What undoes the change.
    pub undo_token: Option<String>,
}

/// What can be told of an entry only when the answer is ready to leave.
#[derive(Debug, Clone)]
pub struct AgentLogResult {
    pub account_id: AccountId,
    pub returned: u32,
    /// How many details were replaced in what the agent was given.
    pub replaced: u32,
}

/// One thing an agent did or was refused, in one account. A call that touched
/// several accounts has an entry in each, with the same `call`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentLogEntry {
    pub id: i64,
    pub call: i64,
    pub at: Millis,
    pub agent_id: AgentId,
    /// The name the agent had then. The agent may be gone.
    pub agent_name: String,
    /// Absent only for a refusal of a call that names no account the agent
    /// may use.
    pub account_id: Option<AccountId>,
    pub tool: AgentTool,
    pub threads: Vec<AgentLogThread>,
    pub query: Option<String>,
    pub filters: Option<String>,
    /// Absent until the answer was ready to leave, as is `replaced`.
    pub returned: Option<u32>,
    pub replaced: Option<u32>,
    pub change: Option<ThreadAction>,
    pub undo_token: Option<String>,
    pub undone: Option<AgentUndone>,
    /// Why the call was refused. Refusals of one kind share an entry for 10
    /// minutes, or for as long as the agents wait for the list to be opened,
    /// and `times` counts them.
    pub refusal: Option<String>,
    pub times: u32,
}

/// A conversation by reference, with the subject it had then. It may be gone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentLogThread {
    pub thread_id: ThreadId,
    pub subject: String,
}

/// That a change was undone, in this entry's account. It is there once
/// nothing of the change is left to put back, in any account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentUndone {
    /// When the last of it was put back.
    pub at: Millis,
    /// The agent's name when it put any of it back, or nothing when the user
    /// undid all of it.
    pub by: Option<String>,
    /// How many conversations were put back, by the agent and by the user.
    pub count: u32,
    /// How many of them the agent put back. The user put back the others.
    pub by_agent: u32,
}

/// How the user's Undo of an agent's change went, from the list of what
/// agents did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AgentUndoOutcome {
    /// `count` of the `of` conversations of the change are back where they
    /// were, what the agent put back itself included. When that is fewer
    /// than all, the others have changed since and stay as they are.
    Undone { count: u32, of: u32 },
    /// Nothing was put back: the mail has changed since.
    Changed,
    /// Nothing was put back: the change is more than 24 hours old.
    TooOld,
}

/// What an agent's read handed over, built again from the mail as it is
/// now by the function that answered the agent: every recognised detail
/// replaced, and no character a person cannot see. It is the whole
/// conversation, which can be more than that read handed over: a long one is
/// handed over in parts, and a message that came since the read is in it
/// too. `given` and `now` say how much more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentHandedOver {
    pub subject: String,
    /// The name of its category.
    pub category: Option<String>,
    /// Why it was sorted there.
    pub reason: Option<String>,
    /// Oldest first.
    pub messages: Vec<AgentHandedMessage>,
    /// How many details are replaced in all of it.
    pub replaced: u32,
    /// How many messages that read handed over, the last of them perhaps in
    /// part.
    pub given: u32,
    /// How many messages the conversation has now: as many as `messages`.
    pub now: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentHandedMessage {
    pub from: Address,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub date: Millis,
    pub subject: String,
    /// The plain text, never the HTML.
    pub text: String,
    /// The names and sizes of its files. Their content is never handed over.
    pub attachments: Vec<AgentHandedFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentHandedFile {
    pub name: String,
    pub size: i64,
}

// ---------- Settings ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    Comfortable,
    Compact,
}

/// Where an open conversation shows. The interface falls back while the window
/// has no room for it, and the choice stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReadingPane {
    Right,
    Below,
    /// In place of the list.
    Hidden,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: Theme,
    pub density: Density,
    pub undo_send_seconds: u32,
    pub load_remote_images: bool,
    /// Show the real address before opening a link from an email.
    pub confirm_links: bool,
    pub notifications: bool,
    pub redact_before_ai: bool,
    pub default_ai_provider: Option<AiProvider>,
    pub sync_days: u32,
    pub reading_pane: ReadingPane,
    /// Then it opens over the mail.
    pub sidebar_hidden: bool,
    /// Chosen sizes in pixels. `None` is the standard size. The interface fits
    /// them to the window, so any value is safe to keep.
    pub sidebar_width: Option<u32>,
    pub list_width: Option<u32>,
    /// Only used while the reading pane is below the list.
    pub list_height: Option<u32>,
    /// Shortcuts without Ctrl or ⌘. People who use voice input turn them off.
    pub single_key_shortcuts: bool,
    /// Whether Deskpost may look for updates by itself. `None` until the user
    /// has answered, which counts as no. A check by hand does not read it.
    pub automatic_update_checks: Option<bool>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            density: Density::Comfortable,
            undo_send_seconds: 10,
            load_remote_images: false,
            confirm_links: true,
            notifications: true,
            redact_before_ai: true,
            default_ai_provider: None,
            sync_days: 90,
            reading_pane: ReadingPane::Right,
            sidebar_hidden: false,
            sidebar_width: None,
            list_width: None,
            list_height: None,
            single_key_shortcuts: true,
            automatic_update_checks: None,
        }
    }
}

// ---------- Updates ----------

/// Who keeps this copy of Deskpost up to date. It never changes while the app runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdatePlace {
    MicrosoftStore,
    SnapStore,
    /// Says that there is a new version, and installs nothing.
    Deb,
    /// Replaces itself.
    Mac,
    /// Nobody, for example a development build.
    None,
}

impl UpdatePlace {
    /// Everywhere else each update command except `update_state` refuses, and
    /// no request is made.
    pub fn updates_here(self) -> bool {
        matches!(self, Self::Deb | Self::Mac)
    }
}

/// The answer of `update_state`, and what the event `update-state` carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateState {
    pub place: UpdatePlace,
    /// The version that is running.
    pub version: String,
    pub status: UpdateStatus,
    /// The version Deskpost was just updated to, to say so once. Only in one
    /// `update-state` after the mail opened, never in the answer of `update_state`.
    pub updated_to: Option<String>,
    /// The version that could not be installed when the user quit, to say so
    /// once. From when the mail opened until the window is loaded again.
    pub failed_on_quit: Option<String>,
}

/// `version` is always the one on offer. In a store and in `None` it stays `Unchecked`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum UpdateStatus {
    /// Not since Deskpost started.
    Unchecked,
    Checking,
    UpToDate {
        checked_at: Millis,
    },
    Downloading {
        version: String,
        /// 0 to 100. Stays 0 when the server does not say how large the file is.
        percent: u8,
    },
    Ready {
        version: String,
        /// False when an earlier run could not install this version, on quit or by
        /// a restart. Then only `update_restart` installs it.
        on_quit: bool,
    },
    /// Until the message that is still going out has left. Stays until
    /// `Installing`, or `Ready` if the restart ends.
    Waiting {
        version: String,
    },
    Installing {
        version: String,
    },
    /// Deskpost does not install it itself, and `offer` says why. The `.deb` stays
    /// in this state during a new check and after one that failed.
    Available {
        version: String,
        offer: UpdateOffer,
    },
    MacTooOld {
        version: String,
        /// The macOS it needs, such as "15" or "15.4".
        needs: String,
    },
    /// The check or the download failed.
    NoAnswer,
    /// The signature does not fit, so the download was dropped.
    NotGenuine,
    NotInstalled {
        version: String,
        /// True in the run in which it failed: `update_restart` tries again. False
        /// when the next start found it: `update_check` has to download it again.
        /// Also false with `old_app`: then nothing is tried again.
        ready: bool,
        /// The folder with the old app, if it could not be put back in its place.
        old_app: Option<String>,
    },
}

/// Why Deskpost does not install a version itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateOffer {
    /// A `.deb` is always installed by hand.
    Package,
    /// Deskpost runs from where it cannot be replaced, such as a disk image, or
    /// a volume that cannot swap the old app for the new one in one step.
    Location,
    /// Another app was put in the place of the running one. A download does not
    /// help: the user has to quit Deskpost and open it again.
    Changed,
    /// This user may not replace Deskpost.
    Rights,
    /// The feed has no signature for it.
    Unsigned,
}

/// The answer of `update_restart`. The interface calls it twice: with `saved`
/// false, and with true once the open draft is saved. If the second call works,
/// Deskpost restarts and there is no answer. A failure is an error, and the
/// restart is over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateRestart {
    /// To the first call: no message is waiting. Save the draft, take no more
    /// input, and call again within 30 seconds. If that cannot be done, call
    /// `update_cancel`.
    Save,
    /// The user ended it, with `update_cancel` or by taking the message back.
    Ended,
    /// To the second call: a message came late. Take input again, and start over
    /// with the first call.
    Again,
}

/// Every command fails with this shape, so the interface can always say what
/// went wrong and what to do about it.
#[derive(Debug, Clone, Serialize, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[error("{message}")]
pub struct AppError {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

impl AppError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            retryable: false,
        }
    }

    pub fn retryable(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            retryable: true,
        }
    }
}

// ---------- Changes waiting to reach the mail server ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum RemoteChange {
    SetSeen { value: bool },
    SetFlagged { value: bool },
    MoveTo { role: FolderRole },
    Expunge,
}

#[derive(Debug, Clone)]
pub struct RemoteOp {
    pub id: i64,
    pub account_id: AccountId,
    pub folder: String,
    /// The numbering `uid` belongs to. Under any other, it names another message.
    pub uid_validity: u32,
    pub uid: u32,
    pub change: RemoteChange,
    pub attempts: u32,
}

/// What the store remembers about a server folder between syncs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderState {
    pub name: String,
    pub role: FolderRole,
    pub uid_validity: u32,
    pub last_uid: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlagState {
    pub uid: u32,
    pub seen: bool,
    pub flagged: bool,
}
