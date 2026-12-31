import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import type { CommandId } from '@/lib/commands'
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

  /** What these conversations are, taken together, and so what to offer for them. */
  function offer(ids: number[]) {
    const wanted = new Set(ids)
    let rows = mail.threads.filter((t) => wanted.has(t.id))
    // The open conversation can be missing from the list, such as after a search.
    const open = mail.detail?.summary
    if (!rows.length && open && wanted.has(open.id)) rows = [open]
    return {
      favourite: rows.length > 0 && rows.every((t) => t.favourite),
      unread: rows.some((t) => t.unread),
      /** With only some of them snoozed, one new time for all makes sense. */
      snoozed: rows.length > 0 && rows.every((t) => t.snoozedUntil !== null),
    }
  }
  const offered = computed(() => offer(mail.targets))
  const favourite = computed(() => offered.value.favourite)
  const unread = computed(() => offered.value.unread)
  const snoozed = computed(() => offered.value.snoozed)
  const binned = computed(() => mail.place === 'trash' || mail.place === 'junk')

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
        return any && !binned.value && mail.place !== 'archive'
      case 'delete':
      case 'junk':
        return any && !binned.value
      case 'snooze':
        return any && !binned.value && !snoozed.value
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
    favourite,
    unread,
    snoozed,
    binned,
    flipFavourite,
    flipUnread,
    can,
  }
})
