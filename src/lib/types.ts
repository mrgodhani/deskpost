// Mirrors crates/core/src/model.rs. Times are Unix milliseconds.

export type MailProvider =
  'gmail' | 'icloud' | 'yahoo' | 'aol' | 'fastmail' | 'proton' | 'zoho' | 'gmx' | 'custom'
export type TlsMode = 'implicit' | 'starttls' | 'loopback'

export interface ServerConfig {
  host: string
  port: number
  tls: TlsMode
}

export interface Account {
  id: string
  provider: MailProvider
  email: string
  displayName: string
  username: string
  imap: ServerConfig
  smtp: ServerConfig
  signature: string
  aiAutoSort: boolean
  /** The provider the person agreed to for automatic sorting. */
  aiAutoSortProvider: AiProvider | null
  createdAt: number
}

export interface AccountInput {
  provider: MailProvider
  email: string
  displayName: string
  username: string
  password: string
  imap: ServerConfig
  smtp: ServerConfig
}

export type AccountPatch = Partial<
  Pick<Account, 'displayName' | 'signature' | 'aiAutoSort' | 'aiAutoSortProvider'>
>

export interface ProviderPreset {
  provider: MailProvider
  name: string
  imap: ServerConfig | null
  smtp: ServerConfig | null
  /** What the person needs before connecting. */
  instructions: string
  /** Where the password for this app is made. `name` is what the provider calls the page. */
  passwordPage: { name: string; url: string } | null
  helpUrl: string | null
}

export interface CheckResult {
  ok: boolean
  message: string
}

export interface ConnectionReport {
  imap: CheckResult
  smtp: CheckResult
}

export interface SyncState {
  accountId: string
  phase: 'idle' | 'syncing' | 'offline' | 'error'
  lastSuccess: number | null
  message: string | null
}

export interface Address {
  name: string | null
  email: string
}

export interface Attachment {
  id: number
  filename: string
  mimeType: string
  size: number
  inline: boolean
}

export interface SortReason {
  source: 'you' | 'rule' | 'builtin' | 'ai'
  text: string
  ruleId: number | null
}

export interface ThreadSummary {
  id: number
  accountId: string
  subject: string
  participants: Address[]
  snippet: string
  lastDate: number
  messageCount: number
  unread: boolean
  favourite: boolean
  hasAttachments: boolean
  categoryId: string | null
  reason: SortReason | null
  snoozedUntil: number | null
  can: ThreadCan
}

/**
 * What would change something if it were done to this conversation alone. The rest can always be
 * done: moving to Trash, marking and choosing a category. Only "mark as unread" does nothing where
 * the user wrote all of it.
 */
export interface ThreadCan {
  archive: boolean
  moveToInbox: boolean
  junk: boolean
  snooze: boolean
}

export interface Message {
  id: number
  threadId: number
  from: Address
  /** Where answers should go. Empty means to `from`. */
  replyTo: Address[]
  to: Address[]
  cc: Address[]
  date: number
  subject: string
  text: string
  hasHtml: boolean
  unread: boolean
  attachments: Attachment[]
  canUnsubscribe: boolean
}

export interface ThreadDetail {
  summary: ThreadSummary
  messages: Message[]
}

export interface MessageFrame {
  /** Address on the mailview protocol, or null when `html` is used. */
  url: string | null
  /** Sample mail only. */
  html: string | null
  blockedRemote: number
}

export type View = 'inbox' | 'favourites' | 'snoozed' | 'sent' | 'archive' | 'trash' | 'junk'

/** A list as a whole. */
export interface ThreadList {
  view: View
  accountId: string | null
  categoryId: string | null
  search: string | null
  unreadOnly: boolean
}

/** A page of one. */
export interface ThreadQuery extends ThreadList {
  cursor: string | null
  limit: number
}

export interface ThreadPage {
  items: ThreadSummary[]
  nextCursor: string | null
}

export interface Counts {
  inboxUnread: number
  favourites: number
  snoozed: number
  drafts: number
  categories: Record<string, number>
}

export type ThreadAction =
  | { type: 'markRead' }
  | { type: 'markUnread' }
  | { type: 'favourite' }
  | { type: 'unfavourite' }
  | { type: 'archive' }
  | { type: 'delete' }
  | { type: 'deleteForever' }
  | { type: 'junk' }
  | { type: 'moveToInbox' }
  | { type: 'snooze'; until: number }
  | { type: 'unsnooze' }
  | { type: 'categorize'; categoryId: string | null; learn: boolean }

export interface Applied {
  undoToken: string | null
  /** The conversations it changed. For the others there was nothing to do. */
  changed: number[]
}

export interface Category {
  id: string
  name: string
  color: CategoryColor
  description: string
  position: number
}

export const CATEGORY_COLORS = [
  'violet',
  'blue',
  'teal',
  'green',
  'amber',
  'orange',
  'rose',
  'slate',
] as const
export type CategoryColor = (typeof CATEGORY_COLORS)[number]

export type RuleField = 'sender' | 'senderDomain' | 'recipient' | 'subject' | 'body' | 'listId'
export type RuleOp = 'is' | 'contains' | 'startsWith' | 'endsWith'

export interface Rule {
  id: number
  field: RuleField
  op: RuleOp
  value: string
  categoryId: string
  enabled: boolean
  position: number
}

export type DraftKind = 'new' | 'reply' | 'replyAll' | 'forward'

export type ReplyKind = 'reply' | 'replyAll'

/** The fields of a reply before the person has changed anything. Worked out in Rust. */
export interface Reply {
  to: Address[]
  cc: Address[]
  subject: string
  body: string
}

export interface DraftAttachment {
  path: string
  filename: string
  size: number
}

export interface Draft {
  id: number
  accountId: string
  to: Address[]
  cc: Address[]
  bcc: Address[]
  subject: string
  body: string
  sourceMessageId: number | null
  kind: DraftKind
  attachments: DraftAttachment[]
  updatedAt: number
  /**
   * The name of the agent that wrote it, as it was then. Only an agent's own tool sets it: a
   * save from the window keeps what is stored. Absent or null for the user's own draft.
   */
  writtenBy?: string | null
}

export interface OutboxItem {
  id: number
  draft: Draft
  sendAt: number
  status: 'waiting' | 'sending' | 'failed'
  error: string | null
}

export type AiProvider = 'openai' | 'anthropic' | 'gemini' | 'openrouter'
/** What is asked about a conversation. */
export type AiThreadTask = 'summarize' | 'draftReply' | 'categorize'
export type AiTask = AiThreadTask | 'draftMessage'

export interface AiProviderSettings {
  provider: AiProvider
  fastModel: string
  writingModel: string
  /** The person confirmed this provider's conditions for the present key. */
  conditionsConfirmed: boolean
}

export interface AiProviderState {
  settings: AiProviderSettings
  name: string
  hasKey: boolean
  ready: boolean
  blockedReason: string | null
  conditions: string[]
  conditionsUrl: string
  /** How long the provider may keep a request, in words. */
  retention: string
  enforced: string[]
  limits: string[]
  policyUrl: string
  keysUrl: string
}

export interface AiAsk {
  task: AiThreadTask
  threadId: number
  instruction: string | null
  provider: AiProvider | null
}

/** Asks for the text of a new message. It answers nothing, so no stored mail goes with it. */
export interface AiMessageAsk {
  accountId: string
  /** Only the names are sent, never the addresses. */
  to: Address[]
  subject: string
  /** What the message should say, in the person's own words. */
  instruction: string
  /** Whether a signature stands in the message, whatever the account says. */
  signed: boolean
  provider: AiProvider | null
}

/** A kind of detail that is replaced before a request is built. */
export type HiddenKind =
  | 'email'
  | 'phone'
  | 'card'
  | 'bankAccount'
  | 'identityNumber'
  | 'birthDate'
  | 'password'
  | 'key'
  | 'signInCode'
  | 'link'

export interface AiPreview {
  token: string
  task: AiTask
  provider: AiProvider
  providerName: string
  host: string
  model: string
  messageCount: number
  wordCount: number
  /** What was replaced. A kind that was not found is left out. */
  hidden: { kind: HiddenKind; count: number }[]
  payload: string
  estimatedInputTokens: number
  estimatedCostUsd: number | null
  retention: string
  expiresAt: number
}

export type AiResult =
  { type: 'text'; text: string } | { type: 'category'; categoryId: string | null; reason: string }

export interface AiLogEntry {
  id: number
  at: number
  provider: AiProvider
  model: string
  task: AiTask
  threadSubject: string
  automatic: boolean
  payload: string
  inputTokens: number | null
  outputTokens: number | null
  ok: boolean
  error: string | null
}

/** What an agent may do in one account. Each level includes the ones before. */
export type AgentLevel = 'none' | 'read' | 'organise' | 'draft'

export interface AgentAccess {
  accountId: string
  level: AgentLevel
}

/** An AI program on this computer that the user added, under the name the user gave it. */
export interface Agent {
  id: number
  name: string
  /** Switched off by the user. Its levels stay. */
  paused: boolean
  createdAt: number
  lastUsedAt: number | null
  /**
   * The accounts the user agreed to for this agent, also when the level is back at 'none'.
   * In every other account it has no access, and the first level there needs consent.
   */
  access: AgentAccess[]
}

/** A new agent with its key, which is shown once and never handed out again. */
export interface AddedAgent {
  agent: Agent
  key: string
}

/** What the settings are told about agent access as a whole. */
export interface AgentsState {
  /** Whether this package of Sortwren offers agent access. Where it does not, the switch is refused. */
  offered: boolean
  /** The switch "Allow agents to connect". */
  allowed: boolean
  /**
   * The full path of the helper that an agent starts, for the command the user copies. `null`
   * where agent access is not offered, and where the helper is not beside the app.
   */
  helper: string | null
  /** How many connections were refused for want of a valid key since Sortwren started. */
  refused: number
  /**
   * Whether an agent can connect now. The switch can be on while nothing listens: after a start
   * at which the listening failed, with a damaged mail file, or while Sortwren restarts or closes.
   */
  listening: boolean
  /** Why nothing listens although the switch is on, in words for the person. `null` otherwise. */
  notListening: string | null
  /** What the mail window says of agents until the list of what they did is opened. */
  news: AgentNews
  /**
   * Every agent waits for the user to open the list of what agents did: more of its entries are
   * new since it was last opened than it keeps. Those can be searches, drafts and refusals, which
   * are no `news`.
   */
  waitForReview: boolean
}

/**
 * What agents read and changed since the user last opened the list of what they did, in
 * conversations. One counts once however often it was read, and once however often it was changed.
 */
export interface AgentNews {
  /** How many agents read or changed anything. */
  agents: number
  /** The name that agent had then, when it is one. */
  name: string | null
  read: number
  changed: number
}

/** An agent as the settings list it. */
export interface AgentStatus extends Agent {
  /** A connection with its key is open now. */
  inUse: boolean
  /**
   * Why a limit would refuse the largest change one call can ask for now, if it would. A smaller
   * change may still pass, and it can still read unless `workStopped`.
   */
  changesStopped: AgentStop | null
  /**
   * None of its searches, reads, changes and drafts is accepted until the user opens the list of
   * what agents did: more of its entries are new since it was last opened than it keeps.
   */
  workStopped: boolean
}

/** The tools whose calls are listed. */
export type AgentTool = 'search' | 'read' | 'change' | 'undo' | 'write_draft' | 'change_draft'

/**
 * Why a limit does not accept an agent's work now: until a time, or until the user has looked at
 * the list of what agents did.
 */
export type AgentStop = { type: 'until'; at: number } | { type: 'review' }

/**
 * What counts towards an agent's limits: the last 10 minutes, and the conversations changed since
 * the user last opened the list of what agents did.
 */
export interface AgentCounts {
  searches: number
  reads: number
  changes: number
  drafts: number
  changesSinceReview: number
}

/** A conversation by reference, with the subject it had then. It may be gone. */
export interface AgentLogThread {
  threadId: number
  subject: string
}

/**
 * One thing an agent did or was refused, in one account. A call that touched several accounts has
 * an entry in each, with the same `call`.
 */
export interface AgentLogEntry {
  id: number
  call: number
  at: number
  agentId: number
  /** The name the agent had then. The agent may be gone. */
  agentName: string
  /** `null` only for a refusal of a call that names no account the agent may use. */
  accountId: string | null
  tool: AgentTool
  threads: AgentLogThread[]
  /** The words of a search. */
  query: string | null
  /** The filters of a search, as JSON. */
  filters: string | null
  /** `null` until the answer was ready to leave, as is `replaced`. */
  returned: number | null
  /** How many details were replaced in what the agent was given. */
  replaced: number | null
  change: ThreadAction | null
  undoToken: string | null
  /**
   * There once nothing of the change is left to put back. `count` conversations were put back,
   * `byAgent` of them by the agent and the others by the user. `by` is the agent's name when it
   * put any back, or `null` when the user undid all of it.
   */
  undone: { at: number; by: string | null; count: number; byAgent: number } | null
  /** Why the call was refused. Refusals of one kind share an entry for 10 minutes, or while agents wait. */
  refusal: string | null
  times: number
}

/**
 * How the user's Undo of an agent's change went. `undone`: `count` of the `of` conversations of
 * the change are back where they were, what the agent put back itself included; when that is
 * fewer than all, the others have changed since. `changed`: nothing was put back, because the mail
 * has changed since. `tooOld`: nothing was put back, because the change is more than 24 hours old.
 */
export type AgentUndoOutcome =
  { type: 'undone'; count: number; of: number } | { type: 'changed' } | { type: 'tooOld' }

/**
 * What an agent's read handed over, built again from the mail as it is now: every recognised
 * detail replaced. It is the whole conversation, which can be more than that read handed over: a
 * long one is handed over in parts, and a message that came since is in it too. `given` and `now`
 * say how much more.
 */
export interface AgentHandedOver {
  subject: string
  /** The name of its category. */
  category: string | null
  /** Why it was sorted there. */
  reason: string | null
  /** Oldest first. */
  messages: AgentHandedMessage[]
  /** How many details are replaced in all of it. */
  replaced: number
  /** How many messages that read handed over, the last of them perhaps in part. */
  given: number
  /** How many messages the conversation has now: as many as `messages`. */
  now: number
}

export interface AgentHandedMessage {
  from: Address
  to: Address[]
  cc: Address[]
  date: number
  subject: string
  /** The plain text, never the HTML. */
  text: string
  /** The names and sizes of its files. Their content is never handed over. */
  attachments: { name: string; size: number }[]
}

/** Where the conversation that is open goes. `hidden` is in place of the list. */
export type ReadingPane = 'right' | 'below' | 'hidden'

export interface Settings {
  theme: 'system' | 'light' | 'dark'
  density: 'comfortable' | 'compact'
  undoSendSeconds: number
  loadRemoteImages: boolean
  confirmLinks: boolean
  notifications: boolean
  redactBeforeAi: boolean
  defaultAiProvider: AiProvider | null
  syncDays: number
  /** Chosen column widths in pixels. `null` is the standard width. */
  sidebarWidth: number | null
  listWidth: number | null
  readingPane: ReadingPane
  /** Behind the Mailboxes button, even with room for it beside the mail. */
  sidebarHidden: boolean
  /** The chosen height of the list above the reading pane, in pixels. `null` is the standard height. */
  listHeight: number | null
  /** Shortcuts without Ctrl or ⌘. */
  singleKeyShortcuts: boolean
  /** `null` until the user has answered. A check by hand does not read it. */
  automaticUpdateChecks: boolean | null
}

/** Who keeps this copy of Sortwren up to date. `none` is a development build, for example. */
export type UpdatePlace = 'microsoftStore' | 'snapStore' | 'deb' | 'mac' | 'none'

export interface UpdateState {
  place: UpdatePlace
  /** The version that is running. */
  version: string
  status: UpdateStatus
  /**
   * The version Sortwren was just updated to, to say so once. Only in one `update-state` after
   * the mail opened, never in the answer of `updateState`.
   */
  updatedTo: string | null
  /**
   * The version that could not be installed when the user quit, to say so once. From when the mail
   * opened until the window is loaded again.
   */
  failedOnQuit: string | null
}

/** `version` is always the one on offer. In a store and in `none` it stays `unchecked`. */
export type UpdateStatus =
  | { type: 'unchecked' }
  | { type: 'checking' }
  | { type: 'upToDate'; checkedAt: number }
  /** `percent` goes from 0 to 100, and stays 0 when the size is not known. */
  | { type: 'downloading'; version: string; percent: number }
  /** `onQuit` is false when an earlier run could not install it. Then only a restart does. */
  | { type: 'ready'; version: string; onQuit: boolean }
  /** Until a message has left. Stays until `installing`, or `ready` if the restart ends. */
  | { type: 'waiting'; version: string }
  | { type: 'installing'; version: string }
  /** `offer` says why Sortwren does not install it. The `.deb` stays here during a new check. */
  | { type: 'available'; version: string; offer: UpdateOffer }
  /** `needs` is a version of macOS, such as "15" or "15.4". */
  | { type: 'macTooOld'; version: string; needs: string }
  /** The check or the download failed. */
  | { type: 'noAnswer' }
  /** The signature does not fit, so the download was dropped. */
  | { type: 'notGenuine' }
  /**
   * `ready`: it failed in this run, and `restartToUpdate` tries again. Otherwise this start found
   * it, and `checkForUpdate` downloads it again. `oldApp` is the folder with the old app, if it
   * could not be put back in its place.
   */
  | { type: 'notInstalled'; version: string; ready: boolean; oldApp: string | null }

/**
 * Why Sortwren does not install it itself: a `.deb` is installed by hand, Sortwren runs from where
 * it cannot be replaced, another app was put in its place while it runs, this user may not replace
 * it, or the feed has no signature for it. A download helps in each case but `changed`.
 */
export type UpdateOffer = 'package' | 'location' | 'changed' | 'rights' | 'unsigned'

/** See `restartToUpdate` in api.ts. */
export type UpdateRestart = 'save' | 'ended' | 'again'

export interface DataInfo {
  path: string
  bytes: number
  version: string
}

export interface AppError {
  code: string
  message: string
  retryable: boolean
}

/** `draft`: the sender wants an email, which opened in the composer. */
export type UnsubscribeOutcome = 'done' | 'opened' | 'draft'

/** Other people's software in the app. `texts` are places in the list of all texts. */
export interface LicenceEntry {
  name: string
  version: string
  licence: string
  /** What the package offered, when there was a choice. */
  offered?: string
  systems: string[]
  source: string
  notes: string[]
  /** Copyright lines that are in no licence text. */
  statements: string[]
  texts: number[]
}
export interface LicenceList {
  entries: LicenceEntry[]
  texts: string[]
}
