import type * as T from './types'

/** Every call the interface can make. Implemented by Rust and by the sample mailbox. */
export interface Backend {
  readonly sample: boolean
  /**
   * Comes first, and can be repeated. The other calls fail until this has succeeded, except
   * `dataInfo`, `presets` and those for updates.
   */
  openMail(): Promise<void>
  /** Sets aside a mail file that is lost, and makes an empty one. */
  startOver(): Promise<void>
  accounts(): Promise<T.Account[]>
  presets(): Promise<T.ProviderPreset[]>
  /**
   * The servers for this address. Asks no one. Without a provider, the address decides. Rejects an
   * address that cannot be connected, and says why.
   */
  accountPresetFor(email: string, provider: T.MailProvider | null): Promise<T.ProviderPreset>
  testAccount(input: T.AccountInput): Promise<T.ConnectionReport>
  addAccount(input: T.AccountInput): Promise<T.Account>
  updateAccount(id: string, patch: T.AccountPatch): Promise<T.Account>
  removeAccount(id: string): Promise<void>
  syncNow(accountId: string | null): Promise<void>
  syncStates(): Promise<T.SyncState[]>

  counts(accountId: string | null): Promise<T.Counts>
  threads(query: T.ThreadQuery): Promise<T.ThreadPage>
  /** Which of these conversations are in this list now, in no particular order. */
  listed(list: T.ThreadList, ids: number[]): Promise<number[]>
  thread(id: number): Promise<T.ThreadDetail>
  messageFrame(id: number, allowRemote: boolean): Promise<T.MessageFrame>
  saveAttachment(id: number): Promise<string | null>
  apply(ids: number[], action: T.ThreadAction): Promise<T.Applied>
  undo(token: string): Promise<void>
  unsubscribe(messageId: number): Promise<T.UnsubscribeOutcome>

  categories(): Promise<T.Category[]>
  saveCategory(category: T.Category): Promise<T.Category>
  deleteCategory(id: string): Promise<void>
  rules(): Promise<T.Rule[]>
  saveRule(rule: T.Rule): Promise<T.Rule>
  deleteRule(id: number): Promise<void>
  resort(): Promise<number>

  /**
   * What a reply to a message starts with: who it goes to, the Cc of a reply to all, the "Re:"
   * subject, and `body` with the account's signature under it once.
   */
  reply(message: T.Message, kind: T.ReplyKind, body: string): Promise<T.Reply>
  drafts(): Promise<T.Draft[]>
  saveDraft(draft: T.Draft): Promise<T.Draft>
  /**
   * A draft an agent wrote, as it is stored now, for the composer. From this call on it is the
   * person's: the agent can no longer change it.
   */
  openDraft(id: number): Promise<T.Draft>
  deleteDraft(id: number): Promise<void>
  send(draft: T.Draft, sendAt: number | null): Promise<T.OutboxItem>
  outbox(): Promise<T.OutboxItem[]>
  cancelSend(id: number): Promise<T.Draft>
  pickAttachments(): Promise<T.DraftAttachment[]>
  contacts(prefix: string): Promise<T.Address[]>

  aiProviders(): Promise<T.AiProviderState[]>
  setAiKey(provider: T.AiProvider, key: string): Promise<T.CheckResult>
  clearAiKey(provider: T.AiProvider): Promise<void>
  saveAiSettings(settings: T.AiProviderSettings): Promise<void>
  aiModels(provider: T.AiProvider): Promise<string[]>
  prepareAi(ask: T.AiAsk): Promise<T.AiPreview>
  prepareAiMessage(ask: T.AiMessageAsk): Promise<T.AiPreview>
  runAi(token: string): Promise<T.AiResult>
  /** Up to `AI_LOG_PAGE` entries older than `before`, newest first. */
  aiLog(before: number | null): Promise<T.AiLogEntry[]>
  clearAiLog(): Promise<void>

  /** Whether this build offers agent access, the switch, and where the helper is. */
  agentsState(): Promise<T.AgentsState>
  /**
   * The switch "Allow agents to connect". On, Sortwren listens for agents on this computer; off,
   * every connection ends at once. Fails with `agents_not_offered` where the build has no agent
   * access.
   */
  allowAgents(allowed: boolean): Promise<void>
  /** In the order they were added. */
  agents(): Promise<T.AgentStatus[]>
  /** A new agent without access to any account. Its key is in this answer and in no other. */
  addAgent(name: string): Promise<T.AddedAgent>
  /** Paused, an agent keeps its levels. Its connections end at once. */
  pauseAgent(id: number, paused: boolean): Promise<void>
  /** Ends the agent's key at once. The new key is in this answer and in no other. */
  renewAgentKey(id: number): Promise<string>
  /** Ends its key, connections and access. Its drafts and what it did stay. */
  removeAgent(id: number): Promise<void>
  /**
   * What an agent may do in an account. `consent`: the user was asked and agreed, for this agent
   * and this account. The first level there fails with `agent_consent` without it.
   */
  setAgentLevel(id: number, accountId: string, level: T.AgentLevel, consent: boolean): Promise<void>
  /**
   * Up to `AGENT_LOG_PAGE` entries of what agents did, older than `before`, newest first. With
   * `null` it is the first page, and counts as the user's look at the list.
   */
  agentLog(before: number | null): Promise<T.AgentLogEntry[]>
  /** The user's own Undo of an agent's change, by the `call` of its entry. */
  undoAgentChange(change: number): Promise<T.AgentUndoOutcome>
  /** Empties the list for all agents. Nothing is undone, and nothing can be undone afterwards. */
  clearAgentLog(): Promise<void>
  /** What the read of this entry handed over, built again. */
  agentHandedOver(entryId: number): Promise<T.AgentHandedOver>

  /**
   * What is known about updates. Listen to `update-state` before the first call, and before
   * `openMail`. The calls below fail with `updates_elsewhere` in a store and in `none`.
   */
  updateState(): Promise<T.UpdateState>
  /**
   * Looks for a newer version, or joins the check that is running. On a Mac it is then
   * downloaded. Does nothing once one is downloading or ready. How it went is in the state: a
   * check that fails is not an error.
   */
  checkForUpdate(): Promise<void>
  /**
   * Installs the update that is ready, in two calls, one restart at a time.
   *
   * 1. With `false`. It waits for messages that are going out or can still be undone. `save`:
   *    save the open draft, take no more input and make the second call within 30 seconds. If
   *    that cannot be done, call `cancelRestart`. `ended`: the user ended it, so there is
   *    nothing to say.
   * 2. With `true`. If it works, Sortwren restarts and there is no answer. `again`: a message
   *    came late, so take input again and start over with the first call.
   *
   * An error ends the restart and says why. Show it, and take input again. One with the code
   * `update_not_put_back` has to stay on screen: the user must act on it before quitting.
   */
  restartToUpdate(saved: boolean): Promise<T.UpdateRestart>
  /** Ends a restart that waits. Does nothing without one. */
  cancelRestart(): Promise<void>
  /** Opens the release page of the version on offer, or of the running one if there is none. */
  openUpdatePage(): Promise<void>

  settings(): Promise<T.Settings>
  saveSettings(settings: T.Settings): Promise<void>
  dataInfo(): Promise<T.DataInfo>
  eraseAll(): Promise<void>
  openExternal(url: string): Promise<void>
  on<K extends keyof BackendEvents>(
    event: K,
    handler: (payload: BackendEvents[K]) => void,
  ): Promise<() => void>
}

/** As many as `ai_log` in commands.rs returns at once. */
export const AI_LOG_PAGE = 50

/** As many as `agent_log` in commands.rs returns at once. */
export const AGENT_LOG_PAGE = 50

export interface BackendEvents {
  'mail-changed': null
  'outbox-changed': null
  /** An agent wrote or changed a draft. */
  'drafts-changed': null
  /**
   * An agent that was never used has reached Sortwren, with its id: the command the user ran
   * works.
   */
  'agent-contact': number
  /** An agent is in use now that was not, or no longer. Load the agents again. */
  'agents-changed': null
  /**
   * A call of an agent was answered. Load what agents did again, and the agents for their last
   * use and their limits.
   */
  'agent-activity': null
  'sync-state': T.SyncState
  /** Background work failed, in words for the user. */
  notice: string
  /** A link inside an email was clicked: a page to confirm, or an address to write to. */
  'link-clicked': string
  /** After every change, and while a download goes on. */
  'update-state': T.UpdateState
  /**
   * "Check for Updates…" in the Mac menu. Opens About and starts a check. On the screen for mail
   * that cannot be opened, it only starts the check.
   */
  'update-asked': null
}

export function toAppError(error: unknown): T.AppError {
  if (error && typeof error === 'object' && 'message' in error && 'code' in error) {
    return error as T.AppError
  }
  const message = error instanceof Error ? error.message : String(error)
  return { code: 'unexpected', message: message || 'Something went wrong.', retryable: true }
}

export const isDesktop = (): boolean => '__TAURI_INTERNALS__' in globalThis

let current: Backend | null = null

export function useBackend(): Backend {
  if (!current) throw new Error('The backend has not been started.')
  return current
}

export function setBackend(backend: Backend): void {
  current = backend
}
