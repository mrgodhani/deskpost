import type * as T from './types'

/** Every call the interface can make. Implemented by Rust and by the sample mailbox. */
export interface Backend {
  readonly sample: boolean
  accounts(): Promise<T.Account[]>
  presets(): Promise<T.ProviderPreset[]>
  /** The servers for this address. Asks no one. Without a provider, the address decides. */
  accountPresetFor(email: string, provider: T.MailProvider | null): Promise<T.ProviderPreset>
  testAccount(input: T.AccountInput): Promise<T.ConnectionReport>
  addAccount(input: T.AccountInput): Promise<T.Account>
  addOauthAccount(provider: T.OauthProvider, email: string, displayName: string): Promise<T.Account>
  cancelOauth(): Promise<void>
  updateAccount(id: string, patch: T.AccountPatch): Promise<T.Account>
  removeAccount(id: string): Promise<void>
  oauthStatus(): Promise<T.OauthStatus>
  setOauthClient(
    provider: T.OauthProvider,
    clientId: string | null,
    clientSecret: string | null,
  ): Promise<T.OauthStatus>
  syncNow(accountId: string | null): Promise<void>
  syncStates(): Promise<T.SyncState[]>

  counts(accountId: string | null): Promise<T.Counts>
  threads(query: T.ThreadQuery): Promise<T.ThreadPage>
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

  drafts(): Promise<T.Draft[]>
  saveDraft(draft: T.Draft): Promise<T.Draft>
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
  runAi(token: string): Promise<T.AiResult>
  /** Up to `AI_LOG_PAGE` entries older than `before`, newest first. */
  aiLog(before: number | null): Promise<T.AiLogEntry[]>
  clearAiLog(): Promise<void>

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

export interface BackendEvents {
  'mail-changed': null
  'outbox-changed': null
  'sync-state': T.SyncState
  /** Background work failed, in words for the user. */
  notice: string
  /** A link inside an email was clicked: a page to confirm, or an address to write to. */
  'link-clicked': string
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
