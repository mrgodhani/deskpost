import { defineStore } from 'pinia'
import { computed } from 'vue'
import type { CommandId } from '@/lib/commands'
import { useCompose } from './compose'
import { useMail } from './mail'
import { useUi } from './ui'

/**
 * What can be done with the open conversation, or with the selected ones. The
 * toolbar, the shortcuts and the palette all ask here, so that they agree.
 */
export const useActions = defineStore('actions', () => {
  const mail = useMail()
  const compose = useCompose()
  const ui = useUi()

  const bulk = computed(() => mail.checked.size > 0)
  /** The open conversation can be missing from the list, such as after a search. */
  const rows = computed(() => {
    const ids = new Set(mail.targets)
    const listed = mail.threads.filter((t) => ids.has(t.id))
    return listed.length ? listed : mail.detail ? [mail.detail.summary] : []
  })
  const favourite = computed(() => rows.value.length > 0 && rows.value.every((t) => t.favourite))
  const unread = computed(() => rows.value.some((t) => t.unread))
  const snoozed = computed(() => rows.value.some((t) => t.snoozedUntil !== null))
  const binned = computed(() => mail.place === 'trash' || mail.place === 'junk')

  const flipFavourite = () => mail.apply({ type: favourite.value ? 'unfavourite' : 'favourite' })
  const flipUnread = () => mail.apply({ type: unread.value ? 'markRead' : 'markUnread' })

  /** False when a command would do nothing here, or not what it says. */
  function can(id: CommandId): boolean {
    const any = mail.targets.length > 0
    const one = mail.openId !== null && !bulk.value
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
        return mail.openId !== null
      case 'undo':
        return ui.lastUndo !== null
      default:
        return true
    }
  }

  return { bulk, rows, favourite, unread, snoozed, binned, flipFavourite, flipUnread, can }
})
