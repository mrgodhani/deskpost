import type { Settings } from './types'

/** The columns a person can resize. The reading pane takes what is left. */
export type Pane = 'sidebar' | 'list'

export const PANES = {
  sidebar: { setting: 'sidebarWidth', min: 200, max: 320, standard: 232, small: 200 },
  list: { setting: 'listWidth', min: 280, max: 560, standard: 380, small: 288 },
} as const

/** The narrowest reading pane in which every toolbar button still fits. */
export const READER_MIN = 400
/** Below this window width the standard columns are the small ones. */
const SMALL_WINDOW = 1024

/**
 * How many columns fit. The window itself never gets this narrow, but zooming in
 * does the same thing: there are fewer pixels to lay out.
 */
export type Layout = 'three' | 'two' | 'one'

export function paneLayout(windowWidth: number): Layout {
  if (windowWidth >= PANES.sidebar.min + PANES.list.min + READER_MIN) return 'three'
  return windowWidth >= PANES.list.min + READER_MIN ? 'two' : 'one'
}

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
 */
export function paneWidths(saved: PaneWidths, windowWidth: number): Record<Pane, number> {
  const fit = (pane: Pane, sidebar = 0) => {
    const { setting, standard, small } = PANES[pane]
    const { min, max } = paneLimits(pane, windowWidth, sidebar)
    return clamp(saved[setting] ?? (windowWidth < SMALL_WINDOW ? small : standard), min, max)
  }
  const sidebar = fit('sidebar')
  return { sidebar, list: fit('list', sidebar) }
}
