import type { ReadingPane, Settings } from './types'

/** The columns a person can resize. The reading pane takes what is left. */
export type Pane = 'sidebar' | 'list'

export const PANES = {
  sidebar: { setting: 'sidebarWidth', min: 200, max: 320, standard: 232, small: 200, wide: 288 },
  list: { setting: 'listWidth', min: 280, max: 560, standard: 380, small: 288, wide: 480 },
} as const

/** What has a line to drag: a column, or the height of the list above the reading pane. */
export type Size = Pane | 'listHeight'

export const settingOf = (size: Size) => (size === 'listHeight' ? size : PANES[size].setting)

/** The names of the choices, the same wherever they are offered. */
export const READING_PLACES: [ReadingPane, string][] = [
  ['right', 'On the right'],
  ['below', 'Below the list'],
  ['hidden', 'Hidden'],
]
/** What to say of a choice the window has no room for. */
export const roomHint = (fits: boolean) => (fits ? undefined : 'Needs a larger window')

/** The narrowest reading pane in which every toolbar button still fits. */
export const READER_MIN = 400
/** With the list above the reading pane: the least height of each, and what the list has by default. */
export const LIST_MIN_HEIGHT = 200
export const READER_MIN_HEIGHT = 360
const LIST_SHARE = 0.4
/** More than the share in all but the highest windows, and as much as fits in the others. */
const LIST_TALL = 640
/** Under this height a message and a reply to it do not show at once, as when zoomed far in. */
const REPLY_MIN_HEIGHT = 480
/** Between a message at the bottom of the window and the buttons it keeps clear of. */
const TOAST_GAP = 8
/** The line above the mail that says that this is the sample mailbox. */
const SAMPLE_BANNER = 32
/** Below this window width the standard columns are the small ones. */
const SMALL_WINDOW = 1024

/**
 * How many columns fit. The window itself never gets this narrow, but zooming in
 * does the same thing: there are fewer pixels to lay out.
 */
export type Room = 'three' | 'two' | 'one'

export function room(windowWidth: number): Room {
  if (windowWidth >= PANES.sidebar.min + PANES.list.min + READER_MIN) return 'three'
  return windowWidth >= PANES.list.min + READER_MIN ? 'two' : 'one'
}

/** Whether the sidebar is beside the mail. If not, it is behind the Mailboxes button. */
export const sidebarBeside = (hidden: boolean, windowWidth: number) =>
  !hidden && room(windowWidth) === 'three'

/** Where the open conversation is. In `turns` it takes the place of the list. */
export type Reading = 'right' | 'below' | 'turns'

/** What is chosen, unless there is no room for it. The choice itself stays. */
export function reading(chosen: ReadingPane, windowWidth: number, height: number): Reading {
  if (chosen === 'hidden' || room(windowWidth) === 'one') return 'turns'
  if (chosen === 'below') return height < LIST_MIN_HEIGHT + READER_MIN_HEIGHT ? 'turns' : 'below'
  return 'right'
}

/** Whether the window has room for a choice. Hidden needs none. */
export const fits = (chosen: ReadingPane, windowWidth: number, height: number) =>
  chosen === 'hidden' || reading(chosen, windowWidth, height) === chosen

/** The height that is left for the panes. */
export const paneHeight = (windowHeight: number, sample: boolean) =>
  windowHeight - (sample ? SAMPLE_BANNER : 0)

export type PaneWidths = Pick<Settings, 'sidebarWidth' | 'listWidth'>

const clamp = (value: number, min: number, max: number) =>
  Math.round(Math.min(Math.max(value, min), Math.max(min, max)))

/** The widths a pane can have now, so that the other columns still fit. */
export function paneLimits(pane: Pane, windowWidth: number, sidebar: number) {
  const { min, max } = PANES[pane]
  const taken = READER_MIN + (pane === 'sidebar' ? PANES.list.min : sidebar)
  return { min, max: clamp(max, min, windowWidth - taken) }
}

/**
 * The widths to draw. When the window is too small for the saved ones the list
 * gives way first, then the sidebar. The saved widths return with the space.
 * The list is a column only with the reading pane on its right, and otherwise has
 * all that is left. A hidden sidebar keeps its width, for the sections of Settings.
 */
export function paneWidths(
  saved: PaneWidths,
  windowWidth: number,
  at: Reading = 'right',
  beside = true,
): Record<Pane, number> {
  const resizable = room(windowWidth) === 'three'
  const fit = (pane: Pane, sidebar = 0) => {
    const { setting, standard, small } = PANES[pane]
    const { min, max } = paneLimits(pane, windowWidth, sidebar)
    return clamp(saved[setting] ?? (windowWidth < SMALL_WINDOW ? small : standard), min, max)
  }
  const sidebar = resizable ? fit('sidebar') : 0
  const taken = beside ? sidebar : 0
  if (at !== 'right') return { sidebar, list: windowWidth - taken }
  return { sidebar, list: resizable ? fit('list', taken) : PANES.list.min }
}

/** From this width a conversation, the header of the list and the selection bar are one line each. */
const WIDE_LIST = 680
export const wideList = (width: number) => width >= WIDE_LIST

/** Every row has the same height, with its hairline: compact, or the standard one. */
export function rowHeight(wide: boolean, compact: boolean) {
  if (wide) return compact ? 36 : 44
  return compact ? 56 : 83
}

/** What the sender has in a wide list. The subjects, the search and the actions start after it. */
export const senderWidth = (width: number) => clamp(width * 0.22, 150, 240)

/** The heights the list can have above the reading pane. */
export const listHeightLimits = (height: number) => ({
  min: LIST_MIN_HEIGHT,
  max: clamp(height - READER_MIN_HEIGHT, LIST_MIN_HEIGHT, Infinity),
})

/** What Settings offers for each size, for anyone who cannot drag. `null` is the standard one. */
export const sizeChoices = (size: Size): [string, number | null][] =>
  size === 'listHeight'
    ? [
        ['Short', LIST_MIN_HEIGHT],
        ['Standard', null],
        ['Tall', LIST_TALL],
      ]
    : [
        ['Narrow', PANES[size].min],
        ['Standard', null],
        ['Wide', PANES[size].wide],
      ]

/** The height to draw. The saved one gives way first, and returns with the space. */
export function listHeight(saved: number | null, height: number): number {
  const { min, max } = listHeightLimits(height)
  return clamp(saved ?? height * LIST_SHARE, min, max)
}

/**
 * Whether a reply takes the whole reading pane. Below the list that depends on the height of the
 * pane, and otherwise on the window, as the pane has nearly all of it.
 */
export const shortReader = (at: Reading, windowHeight: number, readerHeight: number) =>
  at === 'below' ? readerHeight < REPLY_MIN_HEIGHT : windowHeight <= REPLY_MIN_HEIGHT

/** From where to where something reaches, in pixels above the bottom of the window. */
export interface Span {
  from: number
  to: number
}

/**
 * The lowest place, from `start` up, where something `height` high covers none of the others, or
 * nothing if the window has none.
 */
export function clearOf(others: Span[], start: number, height: number, windowHeight: number) {
  let at = start
  for (const { from, to } of [...others].sort((a, b) => a.from - b.from))
    if (to > at - TOAST_GAP && from < at + height + TOAST_GAP) at = to + TOAST_GAP
  return at + height + TOAST_GAP <= windowHeight ? at : null
}
