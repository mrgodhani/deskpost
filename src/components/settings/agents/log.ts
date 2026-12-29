import { plural } from '@/lib/format'
import type { AgentLogEntry, AgentLogThread, AgentTool, ThreadAction } from '@/lib/types'

/**
 * How long a change of an agent can be undone, in hours (`KEEP` in `crates/core`). A test holds
 * this to the number recorded from the app.
 */
export const UNDO_HOURS = 24

/** How many entries the list keeps (`ENTRIES` in `crates/core`). The same test holds it. */
export const LISTED = 10_000

/**
 * One call of an agent, as one row. A call that touched several accounts has an entry in each;
 * they are one thing the agent did, and one Undo takes back all of it.
 */
export interface Listed {
  /** The id of the call, which Undo names. */
  call: number
  /** In the order they were written. They share the agent, the tool and the time. */
  entries: AgentLogEntry[]
  first: AgentLogEntry
  threads: AgentLogThread[]
  accountIds: string[]
  /** How many details were replaced in what was handed over. */
  replaced: number
  /** How much a search or a read handed over, in all its accounts. */
  returned: number
}

/** The rows of the list, newest first. Entries of one call follow each other, as their ids do. */
export function listed(entries: AgentLogEntry[]): Listed[] {
  const rows: Listed[] = []
  for (const entry of entries) {
    const last = rows.at(-1)
    if (last?.call === entry.call) last.entries.unshift(entry)
    else rows.push({ call: entry.call, entries: [entry] } as Listed)
  }
  for (const row of rows) {
    row.first = row.entries[0]!
    row.threads = row.entries.flatMap((entry) => entry.threads)
    row.accountIds = row.entries.flatMap((entry) => entry.accountId ?? [])
    row.replaced = row.entries.reduce((sum, entry) => sum + (entry.replaced ?? 0), 0)
    row.returned = row.entries.reduce((sum, entry) => sum + (entry.returned ?? 0), 0)
  }
  return rows
}

/** What the app knows by id and the list says by name. */
export interface Names {
  account: (id: string) => string
  /** `null` when the category is gone. */
  category: (id: string) => string | null
}

const quoted = (text: string) => `‘${text}’`
const titled = (thread: AgentLogThread | undefined) =>
  thread?.subject.trim() ? quoted(thread.subject.trim()) : 'a conversation with no subject'

/** "Archived 12 conversations": what a change did, for the row and for the name of its Undo. */
export function changed(action: ThreadAction, count: number, names: Names): string {
  const n = plural(count, 'conversation')
  switch (action.type) {
    case 'markRead':
      return `Marked ${n} as read`
    case 'markUnread':
      return `Marked ${n} as unread`
    case 'favourite':
      return `Added ${n} to Favourites`
    case 'unfavourite':
      return `Removed ${n} from Favourites`
    case 'archive':
      return `Archived ${n}`
    case 'delete':
      return `Moved ${n} to Trash`
    case 'moveToInbox':
      return `Moved ${n} to Inbox`
    case 'snooze':
      return `Snoozed ${n}`
    case 'unsnooze':
      return `Unsnoozed ${n}`
    case 'categorize': {
      if (!action.categoryId)
        return `Took ${n} out of ${count === 1 ? 'its category' : 'their categories'}`
      const name = names.category(action.categoryId)
      return name ? `Put ${n} in ${quoted(name)}` : `Put ${n} in a category that is gone now`
    }
    default:
      // No agent can ask for anything else.
      return `Changed ${n}`
  }
}

const REFUSED: Record<AgentTool, string> = {
  search: 'search',
  read: 'read',
  change: 'change',
  undo: 'undo',
  write_draft: 'draft',
  change_draft: 'change to a draft',
}

/**
 * Whether the answer of a search or a read never left: the app lists the call first and notes
 * what it handed over last, just before the answer goes. Without that note nothing was handed over.
 */
export const unfinished = ({ first }: Listed) =>
  (first.tool === 'search' || first.tool === 'read') && !first.refusal && first.returned === null

/** The first line of a row: what happened, in words. */
export function happened(row: Listed, names: Names): string {
  const { first, threads } = row
  if (first.refusal !== null) {
    const times = first.times > 1 ? `Refused ${first.times.toLocaleString()} times` : 'Refused'
    const where = first.accountId ? ` in ${names.account(first.accountId)}` : ''
    return `${times}: ${REFUSED[first.tool]}${where}`
  }
  const open = unfinished(row)
  switch (first.tool) {
    case 'search': {
      const words = first.query?.trim()
      if (!words) return open ? 'Asked to search without words' : 'Searched without words'
      return `${open ? 'Asked to search' : 'Searched'} for ${quoted(words)}`
    }
    case 'read':
      return `${open ? 'Asked to read' : 'Read'} ${titled(threads[0])}`
    case 'change':
      return first.change
        ? changed(first.change, threads.length, names)
        : `Changed ${plural(threads.length, 'conversation')}`
    case 'undo':
      return `Took back its change to ${plural(threads.length, 'conversation')}`
    case 'write_draft':
      return threads.length ? `Wrote a draft in ${titled(threads[0])}` : 'Wrote a draft'
    case 'change_draft':
      return threads.length ? `Changed its draft in ${titled(threads[0])}` : 'Changed its draft'
  }
}

/** The second line: who, where, and how much was replaced. */
export function byWhom(row: Listed, names: Names): string {
  const { first, accountIds, replaced } = row
  const parts = [first.agentName]
  // A refusal names its account in the first line.
  if (first.refusal === null) parts.push(...accountIds.map(names.account))
  if (replaced) parts.push(`${plural(replaced, 'detail')} replaced`)
  if (unfinished(row)) parts.push('not finished, nothing was handed over')
  return parts.join(', ')
}

const PLACES: Record<string, string> = {
  inbox: 'in Inbox',
  snoozed: 'snoozed',
  sent: 'in Sent',
  archive: 'in Archive',
  trash: 'in Trash',
}

const day = (at: number) =>
  new Date(at).toLocaleDateString([], { day: 'numeric', month: 'short', year: 'numeric' })

/** What narrowed a search besides its words, or nothing. */
export function narrowed(filters: string | null, names: Names): string {
  let set: Record<string, unknown>
  try {
    set = (JSON.parse(filters ?? '{}') ?? {}) as Record<string, unknown>
  } catch {
    return ''
  }
  const { place, categoryId, unread, after, before } = set
  const category = typeof categoryId === 'string' ? names.category(categoryId) : null
  return [
    typeof place === 'string' && PLACES[place],
    unread === true && 'unread',
    unread === false && 'read',
    typeof categoryId === 'string' &&
      (category ? `in the category ${quoted(category)}` : 'in a category that is gone now'),
    typeof after === 'number' && `from ${day(after)}`,
    typeof before === 'number' && `before ${day(before)}`,
  ]
    .filter(Boolean)
    .join(', ')
}

/** How the person's Undo went, or why there is none, as the row keeps saying it. */
export type Settled =
  | { type: 'undone'; count: number; of: number; by: string | null }
  | { type: 'changed' }
  | { type: 'tooOld' }

/**
 * What the list itself knows of a change: what was put back once nothing is left to put back, and
 * whether it is too old. `null` while Undo is still offered, or where there never was one.
 */
export function settledIn(row: Listed, now: number): Settled | null {
  const { first, entries, threads } = row
  if (first.tool !== 'change' || first.refusal !== null) return null
  const back = entries.flatMap((entry) => entry.undone ?? [])
  if (back.length) {
    const count = back.reduce((sum, undone) => sum + undone.count, 0)
    const byAgent = back.reduce((sum, undone) => sum + undone.byAgent, 0)
    if (!count) return { type: 'changed' }
    const by = byAgent === count ? (back.find((undone) => undone.by)?.by ?? null) : null
    return { type: 'undone', count, of: threads.length, by }
  }
  if (first.at < now - UNDO_HOURS * 3_600_000) return { type: 'tooOld' }
  return null
}

/** Whether Undo can be asked for: a change that changed something and names what undoes it. */
export const undoable = ({ first, threads }: Listed) =>
  first.tool === 'change' && first.refusal === null && !!first.undoToken && threads.length > 0

/** The words that stand where Undo stood. */
export function outcome(settled: Settled): string {
  if (settled.type === 'changed') return 'Can no longer be undone: the mail has changed since'
  if (settled.type === 'tooOld') return `Can no longer be undone: more than ${UNDO_HOURS} hours ago`
  const { count, of, by } = settled
  if (count >= of) return by ? `Undone by ${by}` : 'Undone'
  const others = of - count === 1 ? 'the other has' : 'the others have'
  return `Undone for ${count.toLocaleString()} of ${of.toLocaleString()}: ${others} changed since`
}
