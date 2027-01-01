import type { AppError, Message, ThreadSummary, View } from '../types'

/** A conversation as the sample mailbox keeps it. */
export interface Stored {
  /** What can be done with it follows from the rest, so it is worked out when asked for. */
  detail: { summary: Omit<ThreadSummary, 'can'>; messages: Message[] }
  view: View
  html: string | null
  /** The person chose its category, or that it has none. No rule changes that. */
  chosen: boolean
}

/** Goes through JSON, as the desktop bridge does, so reactive objects are accepted too. */
export const clone = <V>(value: V): V => JSON.parse(JSON.stringify(value)) as V

export const fail = (code: string, message: string): never => {
  throw { code, message, retryable: false } satisfies AppError
}

export const gone = (what: string): never =>
  fail('not_found', `That ${what} no longer exists. Refresh the list and try again.`)
