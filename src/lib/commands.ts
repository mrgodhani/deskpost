export type CommandGroup = 'Message' | 'Move around' | 'Write' | 'App'

export interface CommandInfo {
  label: string
  /** Shown to the user, and matched against key presses. "G I" is a sequence. */
  keys?: string
  group: CommandGroup
}

/** The one list behind the toolbar, the command palette and the shortcut sheet. */
export const COMMANDS = {
  reply: { label: 'Reply', keys: 'R', group: 'Message' },
  replyAll: { label: 'Reply all', keys: 'A', group: 'Message' },
  forward: { label: 'Forward', keys: 'F', group: 'Message' },
  archive: { label: 'Archive', keys: 'E', group: 'Message' },
  moveToInbox: { label: 'Move to Inbox', group: 'Message' },
  delete: { label: 'Delete', keys: '#', group: 'Message' },
  deleteForGood: { label: 'Delete for good', group: 'Message' },
  junk: { label: 'Mark as junk', keys: '!', group: 'Message' },
  bringBack: { label: 'Bring back now', group: 'Message' },
  snooze: { label: 'Snooze', keys: 'H', group: 'Message' },
  favourite: { label: 'Favourite', keys: 'S', group: 'Message' },
  unread: { label: 'Mark as unread', keys: 'U', group: 'Message' },
  categorize: { label: 'Change category', keys: 'L', group: 'Message' },
  askAi: { label: 'Ask AI', keys: 'I', group: 'Message' },
  undo: { label: 'Undo', keys: 'Z', group: 'Message' },
  next: { label: 'Next conversation', keys: 'J', group: 'Move around' },
  previous: { label: 'Previous conversation', keys: 'K', group: 'Move around' },
  select: { label: 'Select conversation', keys: 'X', group: 'Move around' },
  selectAll: { label: 'Select all shown', keys: 'Mod+A', group: 'Move around' },
  search: { label: 'Search', keys: '/', group: 'Move around' },
  goInbox: { label: 'Go to Inbox', keys: 'G I', group: 'Move around' },
  goFavourites: { label: 'Go to Favourites', keys: 'G S', group: 'Move around' },
  goDrafts: { label: 'Go to Drafts', keys: 'G D', group: 'Move around' },
  goSent: { label: 'Go to Sent', keys: 'G T', group: 'Move around' },
  goArchive: { label: 'Go to Archive', keys: 'G E', group: 'Move around' },
  compose: { label: 'New message', keys: 'C', group: 'Write' },
  palette: { label: 'Command palette', keys: 'Mod+K', group: 'App' },
  sync: { label: 'Check for new mail', keys: 'Mod+R', group: 'App' },
  settings: { label: 'Settings', keys: 'Mod+,', group: 'App' },
  agentSettings: { label: 'Agent settings', group: 'App' },
  reviewAgents: { label: 'Review what agents did', group: 'App' },
  theme: { label: 'Switch between light and dark', group: 'App' },
  readingRight: { label: 'Reading pane on the right', group: 'App' },
  readingBelow: { label: 'Reading pane below the list', group: 'App' },
  readingHidden: { label: 'Hide the reading pane', group: 'App' },
  sidebar: { label: 'Show or hide the sidebar', group: 'App' },
  checkUpdates: { label: 'Check for updates', group: 'App' },
  shortcuts: { label: 'Keyboard shortcuts', keys: '?', group: 'App' },
} as const satisfies Record<string, CommandInfo>

export type CommandId = keyof typeof COMMANDS

/**
 * What is done with whole conversations, in the order in which it is offered. When each applies,
 * and what it does, is in `src/stores/actions.ts`.
 */
export const CONVERSATION_COMMANDS = [
  'archive',
  'moveToInbox',
  'delete',
  'deleteForGood',
  'junk',
  'bringBack',
  'snooze',
  'favourite',
  'unread',
  'categorize',
] as const satisfies readonly CommandId[]

export type ConversationCommand = (typeof CONVERSATION_COMMANDS)[number]

export const isConversationCommand = (id: CommandId): id is ConversationCommand =>
  (CONVERSATION_COMMANDS as readonly CommandId[]).includes(id)

const PLACE: Partial<Record<ConversationCommand, ConversationCommand>> = {
  moveToInbox: 'archive',
  deleteForGood: 'delete',
  bringBack: 'snooze',
}
/** Some take turns in one place. The focus and the Tab stop stay there when one follows another. */
export const placeOf = (id: ConversationCommand) => PLACE[id] ?? id

export const isMac = /mac/i.test(globalThis.navigator?.platform ?? '')

/** "Mod+K" becomes ["⌘", "K"] on a Mac and ["Ctrl", "K"] elsewhere. */
export const keyParts = (keys: string): string[] =>
  keys.split(/[+ ]/).map((k) => (k === 'Mod' ? (isMac ? '⌘' : 'Ctrl') : k))

const isTyping = (target: EventTarget | null) =>
  target instanceof HTMLElement &&
  (target.isContentEditable || /^(input|textarea|select)$/i.test(target.tagName))

const SEQUENCE_MS = 1000

/** Keys that act without Ctrl or ⌘. A person can turn these off. */
export const isSingleKey = (keys: string) => !keys.startsWith('Mod+')

const pressed = (event: KeyboardEvent) =>
  event.key.length === 1 ? event.key.toUpperCase() : event.key

/** Whether this is the key of a command that is held with Ctrl or ⌘. */
export const isKeyOf = (id: CommandId, event: KeyboardEvent) =>
  (isMac ? event.metaKey : event.ctrlKey) &&
  !event.altKey &&
  (COMMANDS[id] as CommandInfo).keys === `Mod+${pressed(event)}`

/**
 * Turns key presses into command ids. Single keys never fire while typing. What
 * is not `ours` just now is left to the system.
 */
export function createKeyReader(
  run: (id: CommandId) => void,
  blocked: () => boolean,
  singles: () => boolean = () => true,
  ours: (id: CommandId) => boolean = () => true,
) {
  const entries = Object.entries(COMMANDS) as [CommandId, CommandInfo][]
  let pending: { key: string; at: number } | null = null

  return (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.isComposing) return
    const mod = isMac ? event.metaKey : event.ctrlKey
    const key = pressed(event)
    if (mod && !event.altKey) {
      const hit = entries.find(([id]) => isKeyOf(id, event))
      if (hit && (!blocked() || hit[0] === 'palette') && ours(hit[0])) {
        event.preventDefault()
        run(hit[0])
      }
      return
    }
    if (event.metaKey || event.ctrlKey || event.altKey || blocked() || isTyping(event.target))
      return
    if (!singles()) return
    const first = pending && event.timeStamp - pending.at < SEQUENCE_MS ? pending.key : null
    pending = null
    const hit = entries.find(([, c]) => c.keys === (first ? `${first} ${key}` : key))
    if (hit) {
      event.preventDefault()
      run(hit[0])
    } else if (!first && entries.some(([, c]) => c.keys?.startsWith(`${key} `))) {
      pending = { key, at: event.timeStamp }
    }
  }
}
