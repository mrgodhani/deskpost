import { onBeforeUpdate, onUpdated } from 'vue'

/** Where a menu opens that has no button of its own, and what gives the focus back after it. */
export interface MenuPoint {
  x: number
  y: number
  focus: () => void
}

/** Whether nothing has the focus, as when the control that had it is gone. */
export const isFocusFree = () => !document.activeElement || document.activeElement === document.body

/**
 * Gives the focus a place when what held it is gone: back where it came from,
 * or else the open conversation, or else the main pane, or the list when that
 * has the only column. Focus that has already moved somewhere is left alone.
 */
export function restoreFocus(to: Element | null = null) {
  const places = [
    to === document.body ? null : to,
    document.querySelector('#conversations [aria-current=true]'),
    document.querySelector('main'),
    document.querySelector('#conversations'),
  ]
  for (const place of places) {
    if (!isFocusFree()) return
    // What is off screen does not take it.
    if (place instanceof HTMLElement && place.isConnected) place.focus()
  }
}

/** Calls `place` when a redraw of this component took away the control with the focus. */
export function onFocusLost(held: () => boolean, place: () => void) {
  let had = false
  onBeforeUpdate(() => void (had ||= held()))
  onUpdated(() => {
    if (had && isFocusFree()) place()
    had = false
  })
}
