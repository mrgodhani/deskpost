import { defineStore } from 'pinia'
import { computed, ref, shallowRef } from 'vue'
import {
  COMMANDS,
  CONVERSATION_COMMANDS,
  isConversationCommand,
  type CommandId,
  type CommandInfo,
  type ConversationCommand,
} from '@/lib/commands'
import type { IconName } from '@/lib/icons'
import type { ThreadAction, ThreadCan } from '@/lib/types'
import { useAgents } from './agents'
import { useCompose } from './compose'
import { useMail } from './mail'
import { usePanes } from './panes'
import { useSettings } from './settings'
import { useUi } from './ui'
import { useUpdates } from './updates'

/** Where a menu can belong: the toolbar, the selection bar or the menu of a row. */
export type Surface = 'toolbar' | 'bar' | 'row'

/** The open menu for a time or a category. There is one at most. */
export interface OpenMenu {
  id: 'snooze' | 'categorize'
  at: Surface
  /** What it was opened for. Some of it can leave the list meanwhile. */
  ids: number[]
}

/** Something that can be done with some conversations, as they are now. */
export interface Offer {
  id: ConversationCommand
  /** What it does now, such as "Mark as read". */
  name: string
  keys?: string
  icon: IconName
  /** Says something about the mail. The others clear it away. */
  marks: boolean
  danger?: boolean
  /** Only for what is switched on and off. */
  pressed?: boolean
  /** Does it to the conversations that were asked about, whatever is open or selected by then. */
  run: () => void
}

/**
 * What can be done with the open conversation, with the selected ones or with a row. The toolbar,
 * the selection bar, the row menu, the shortcuts and the palette all ask here, so that they agree.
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

  const menu = shallowRef<OpenMenu | null>(null)
  const menuAt = (at: Surface) => (menu.value?.at === at ? menu.value : null)
  /** Closes the menu that belongs there, and no other. */
  function shut(at: Surface) {
    if (menuAt(at)) menu.value = null
  }

  /**
   * What to offer for these conversations taken together, in order: what changes something for at
   * least one of them. `at` is where the menus of Snooze and Change category open.
   */
  function offers(ids: number[], at: Surface): Offer[] {
    if (!ids.length) return []
    const wanted = new Set(ids)
    let rows = mail.threads.filter((t) => wanted.has(t.id))
    // The open conversation can be missing from the list, such as after a search.
    const open = mail.detail?.summary
    if (!rows.length && open && wanted.has(open.id)) rows = [open]
    const any = (what: keyof ThreadCan) => rows.some((t) => t.can[what])
    // In Trash and Junk mail is brought back or deleted for good, and nothing else.
    const here = mail.place !== 'trash' && mail.place !== 'junk'
    // What is in Archive is filed already. There, archiving could only bring back a message that
    // was deleted from the conversation.
    const archive = here && mail.place !== 'archive' && any('archive')
    // With only some of them snoozed, one new time for all makes sense.
    const snoozed = rows.length > 0 && rows.every((t) => t.snoozedUntil !== null)
    // Its button stays while its menu is open, though all that is left may be snoozed.
    const choosing = menuAt(at)?.id === 'snooze'
    const favourite = rows.length > 0 && rows.every((t) => t.favourite)
    const unread = rows.some((t) => t.unread)

    const act = (action: ThreadAction) => () => void mail.apply(action, { ids })
    const ask = (id: OpenMenu['id']) => () => {
      // Asked for from the palette over Settings, it would come up on the way back to the mail.
      if (ui.screen === 'mail') menu.value = { id, at, ids }
    }
    type Found = Omit<Offer, 'id' | 'name' | 'keys' | 'marks'> & { name?: string }
    const found: Record<ConversationCommand, Found | false> = {
      archive: archive && { icon: 'archive', run: act({ type: 'archive' }) },
      moveToInbox: !archive &&
        (!here || any('moveToInbox')) && {
          icon: here ? 'unarchive' : 'inbox',
          run: act({ type: 'moveToInbox' }),
        },
      delete: here && { icon: 'delete', run: act({ type: 'delete' }) },
      deleteForGood: !here && { icon: 'delete', danger: true, run: () => mail.askForGood(ids) },
      junk: here && any('junk') && { icon: 'junk', run: act({ type: 'junk' }) },
      bringBack: here &&
        snoozed &&
        !choosing && { icon: 'bringBack', run: act({ type: 'unsnooze' }) },
      snooze: (choosing || (here && !snoozed && any('snooze'))) && {
        icon: 'snooze',
        run: ask('snooze'),
      },
      favourite: {
        icon: 'favourite',
        name: favourite ? 'Remove from Favourites' : undefined,
        pressed: favourite,
        run: act({ type: favourite ? 'unfavourite' : 'favourite' }),
      },
      unread: {
        icon: unread ? 'read' : 'unread',
        name: unread ? 'Mark as read' : undefined,
        run: act({ type: unread ? 'markRead' : 'markUnread' }),
      },
      categorize: { icon: 'categorize', run: ask('categorize') },
    }
    return CONVERSATION_COMMANDS.flatMap((id) => {
      const it = found[id]
      const { label, keys }: CommandInfo = COMMANDS[id]
      const marks = id === 'favourite' || id === 'unread' || id === 'categorize'
      return it ? [{ ...it, id, name: it.name ?? label, keys, marks }] : []
    })
  }

  /** For the selected conversations, or else for the open one. */
  const offered = computed(() => offers(mail.targets, bulk.value ? 'bar' : 'toolbar'))
  /** The same for one command, for the keys and the palette. */
  function offerOf(id: CommandId): Offer | undefined {
    // The palette also opens over Settings, where the mail that would be gone is not in sight.
    if (!ready.value || (id === 'deleteForGood' && ui.screen !== 'mail')) return undefined
    return offered.value.find((offer) => offer.id === id)
  }

  /** False when a command would do nothing here, or not what it says. */
  function can(id: CommandId): boolean {
    if (isConversationCommand(id)) return offerOf(id) !== undefined
    // Where they take turns, the list keeps the place while selecting.
    const one = mail.openId !== null && !(bulk.value && panes.reading === 'turns')
    switch (id) {
      case 'reply':
      case 'replyAll':
      case 'forward':
        return one
      case 'askAi':
        return one && !compose.docked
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

  return { bulk, focusedRow, ready, menuAt, shut, offers, offered, offerOf, can }
})
