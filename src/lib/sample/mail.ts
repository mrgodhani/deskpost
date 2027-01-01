import type {
  Address,
  AiPreview,
  AiProvider,
  AiTask,
  AiThreadTask,
  Category,
  Rule,
  SortReason,
} from '../types'
import facts from './facts.json'
import mail from './mail.json'

/**
 * Invented people, companies and messages. Shown only in the sample mailbox.
 *
 * mail.json holds what a person wrote. facts.json holds what the app makes of it: where each message
 * is sorted and why, what each AI provider is asked, and what is known about them. The app's own
 * code writes it, so the sample cannot say something the app does not. Never edit it by hand; see
 * crates/ai/src/tests/sample.rs.
 */
export interface SampleThread {
  from: Address
  to?: Address[]
  subject: string
  /** Oldest first. A leading "> " marks a message written by the mailbox owner. */
  messages: string[]
  hoursAgo: number
  account?: 'work' | 'home'
  unread?: boolean
  favourite?: boolean
  files?: { filename: string; mimeType: string; size: number }[]
  newsletter?: boolean
  /** The header a mailing list puts in its mail. */
  listId?: string
  /** The category the mailbox owner chose. */
  moved?: string
  view?: 'inbox' | 'archive' | 'sent' | 'trash' | 'junk'
  html?: string
}

export interface ProviderFacts {
  provider: AiProvider
  name: string
  host: string
  conditions: string[]
  conditionsUrl: string
  enforced: string[]
  limits: string[]
  retention: string
  policyUrl: string
  keysUrl: string
  fastModel: string
  writingModel: string
  /** Everything a request holds besides its text, with the model named above. */
  settings: Record<AiTask, string>
  /** US dollars: one part for the answer, one for each million tokens sent. */
  cost: Record<AiTask, { fixed: number; perMillion: number }>
}

/** One complete request about one of the threads. */
export interface SampleRequest {
  now: number
  thread: number
  task: AiThreadTask
  instruction: string | null
  redact: boolean
  payload: string
  messageCount: number
  wordCount: number
  hidden: AiPreview['hidden']
  estimatedInputTokens: number
  estimatedCostUsd: number | null
}

/** One complete request for a new message. */
export interface SampleDraft extends Omit<SampleRequest, 'thread' | 'task' | 'instruction'> {
  instruction: string
  to: Address[]
  subject: string
  /** Whether a signature stands in the message. */
  signed: boolean
}

export interface SampleFacts {
  /** One for each thread, in the same order. */
  sorted: ({ categoryId: string; reason: SortReason } | null)[]
  /** The same without the owner's rules and choices. */
  builtin: ({ categoryId: string; reason: SortReason } | null)[]
  providers: ProviderFacts[]
  /** The fixed instructions. */
  instructions: Record<AiTask, string>
  /** Complete requests, which the tests compare with what the sample mailbox shows. */
  requests: SampleRequest[]
  drafts: SampleDraft[]
}

export const SAMPLE_CATEGORIES = mail.categories as Category[]
export const SAMPLE_RULES = mail.rules as Rule[]
export const SAMPLE_THREADS = mail.threads as SampleThread[]
export const FACTS = facts as unknown as SampleFacts
