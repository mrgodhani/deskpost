/** Whether nothing has the focus, as when the control that had it is gone. */
export const isFocusFree = () => !document.activeElement || document.activeElement === document.body

/**
 * Gives the focus a place when what held it is gone: back where it came from,
 * or else the open conversation, or else the main pane. Focus that has already
 * moved somewhere is left alone.
 */
export function restoreFocus(to: Element | null = null) {
  if (!isFocusFree()) return
  const target =
    to instanceof HTMLElement && to !== document.body && to.isConnected
      ? to
      : (document.querySelector<HTMLElement>('#conversations [aria-current=true]') ??
        document.querySelector<HTMLElement>('main'))
  target?.focus()
}
