import type { SortReason, ThreadAction, View } from '../types'
import { fail, type Stored } from './shared'
import type { RuleChange, Sorting } from './sorting'

/** What of a conversation a change sets, and an undo puts back unless it was set again. */
export type Property = 'read' | 'favourite' | 'place' | 'category'

export const PROPERTY: Record<ThreadAction['type'], Property | null> = {
  markRead: 'read',
  markUnread: 'read',
  favourite: 'favourite',
  unfavourite: 'favourite',
  archive: 'place',
  delete: 'place',
  moveToInbox: 'place',
  junk: 'place',
  snooze: 'place',
  unsnooze: 'place',
  categorize: 'category',
  // Nothing puts this back.
  deleteForever: null,
}

/** How a conversation is now, to compare and to put back later. */
export const kept = ({ view, chosen, detail }: Stored, property: Property): string => {
  const { summary, messages } = detail
  return JSON.stringify(
    {
      read: messages.map((message) => message.unread),
      favourite: summary.favourite,
      place: [view, summary.snoozedUntil],
      category: [summary.categoryId, summary.reason, chosen],
    }[property],
  )
}

/** Puts back what `kept` returned. */
export function restore(stored: Stored, property: Property, before: string, file: Sorting['file']) {
  const { summary, messages } = stored.detail
  const was: unknown = JSON.parse(before)
  if (property === 'read') {
    messages.forEach((message, i) => (message.unread = (was as boolean[])[i]!))
    summary.unread = messages.some((message) => message.unread)
  } else if (property === 'favourite') summary.favourite = was as boolean
  else if (property === 'place') [stored.view, summary.snoozedUntil] = was as [View, number | null]
  else {
    const [id, reason, chosen] = was as [string | null, SortReason | null, boolean]
    file(stored, id && reason ? { categoryId: id, reason } : null, chosen)
  }
}

interface Change {
  property: Property
  before: Map<number, string>
  rules: RuleChange[]
}

/**
 * What can be undone. A token works once, and only for the conversations of which the same was not
 * changed again since.
 */
export function createUndo(
  threads: Map<number, Stored>,
  { file, unlearn }: Pick<Sorting, 'file' | 'unlearn'>,
  newId: () => number,
) {
  const changes = new Map<string, Change>()
  /** The last change of each property of a conversation. */
  const latest = new Map<string, string>()
  const key = (id: number, property: Property) => `${id} ${property}`
  return {
    /** Notes a change. `before` has what `kept` returned for each conversation. */
    note(property: Property, before: Map<number, string>, rules: RuleChange[]): string {
      const token = `undo-${newId()}`
      changes.set(token, { property, before, rules })
      for (const id of before.keys()) latest.set(key(id, property), token)
      return token
    },
    undo(token: string) {
      const change = changes.get(token)
      changes.delete(token)
      const left = [...(change?.before ?? [])].filter(
        ([id]) => threads.has(id) && latest.get(key(id, change!.property)) === token,
      )
      if (!change || !left.length)
        return fail(
          'undo_expired',
          'This change can no longer be undone, because it was already undone or the mail has changed since. Nothing was changed.',
        )
      for (const [id, before] of left) restore(threads.get(id)!, change.property, before, file)
      change.rules.toReversed().forEach(unlearn)
    },
  }
}
