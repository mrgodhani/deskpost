import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import type { CommandId } from '@/lib/commands'
import type { ThreadCan } from '@/lib/types'
import { useAgents } from './agents'
import { useCompose } from './compose'
import { useMail } from './mail'
import { usePanes } from './panes'
import { useSettings } from './settings'
import { useUi } from './ui'
import { useUpdates } from './updates'

/**
 * What can be done with the open conversation, or with the selected ones. The
 * toolbar, the shortcuts and the palette all ask here, so that they agree.
 */
export const useActions = defineStore('actions', () => {
  const mail = useMail()
  const compose = useCompose()
  const panes = usePanes()
  const settings = useSettings()
  const ui = useUi()
  const updates = useUpdates()
  const agents = useAgents()

  const bulk = computed(() => mail.checked.size > 0)
  /** The row with the focus, also while a dialog has it and will give it back. */
  const focusedRow = ref<number | null>(null)
  /** Nothing is done to a selection that cannot be seen, such as after a failed refresh. */
  const ready = computed(
    () => !bulk.value || (!mail.listError && !(mail.loading && !mail.threads.length)),
  )

  const binned = computed(() => mail.place === 'trash' || mail.place === 'junk')

  /**
   * What these conversations are, taken together, and so what to offer for them: what changes
   * something for at least one of them.
   */
  function offer(ids: number[]) {
    const wanted = new Set(ids)
    let rows = mail.threads.filter((t) => wanted.has(t.id))
    // The open conversation can be missing from the list, such as after a search.
    const open = mail.detail?.summary
    if (!rows.length && open && wanted.has(open.id)) rows = [open]
    const any = (what: keyof ThreadCan) => rows.some((t) => t.can[what])
    // In Trash and Junk mail is brought back or deleted for good, and nothing else.
    const here = !binned.value
    // What is in Archive is filed already. There, archiving could only bring back a message that
    // was deleted from the conversation.
    const archive = here && mail.place !== 'archive' && any('archive')
    // With only some of them snoozed, one new time for all makes sense.
    const snoozed = rows.length > 0 && rows.every((t) => t.snoozedUntil !== null)
    return {
      favourite: rows.length > 0 && rows.every((t) => t.favourite),
      unread: rows.some((t) => t.unread),
      archive,
      moveToInbox: !archive && (!here || any('moveToInbox')),
      delete: here,
      deleteForGood: !here,
      junk: here && any('junk'),
      snooze: here && !snoozed && any('snooze'),
      bringBack: here && snoozed,
    }
  }
  const offered = computed(() => offer(mail.targets))
  const favourite = computed(() => offered.value.favourite)
  const unread = computed(() => offered.value.unread)

  const flipFavourite = () => mail.apply({ type: favourite.value ? 'unfavourite' : 'favourite' })
  const flipUnread = () => mail.apply({ type: unread.value ? 'markRead' : 'markUnread' })

  /** False when a command would do nothing here, or not what it says. */
  function can(id: CommandId): boolean {
    const any = mail.targets.length > 0 && ready.value
    // Where they take turns, the list keeps the place while selecting.
    const one = mail.openId !== null && !(bulk.value && panes.reading === 'turns')
    switch (id) {
      case 'reply':
      case 'replyAll':
      case 'forward':
        return one
      case 'askAi':
        return one && !compose.docked
      case 'archive':
      case 'delete':
      case 'junk':
      case 'snooze':
        return any && offered.value[id]
      case 'favourite':
      case 'unread':
      case 'categorize':
        return any
      case 'select':
        return (
          mail.openId !== null ||
          (bulk.value && panes.reading === 'turns') ||
          (mail.listPlace && mail.threads.some((t) => t.id === focusedRow.value))
        )
      case 'next':
      case 'previous':
        // Drafts and Outbox have none, and the one before them would open its mail unseen.
        return mail.listPlace
      case 'selectAll':
        return mail.listPlace && mail.threads.length > 0 && !mail.listError
      case 'undo':
        return ui.lastUndo !== null
      // What is chosen, also while the window has no room for it.
      case 'readingRight':
        return settings.values.readingPane !== 'right'
      case 'readingBelow':
        return settings.values.readingPane !== 'below'
      case 'readingHidden':
        return settings.values.readingPane !== 'hidden'
      case 'checkUpdates':
        return updates.canCheck
      case 'reviewAgents':
        // Without agent access there is no list.
        return agents.state?.offered !== false
      default:
        return true
    }
  }

  return {
    bulk,
    focusedRow,
    ready,
    offer,
    offered,
    favourite,
    unread,
    flipFavourite,
    flipUnread,
    can,
  }
})
