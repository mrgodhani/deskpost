/**
 * Gives the focus a place when what held it is gone: back where it came from,
 * or else the open conversation, or else the main pane. Focus that has already
 * moved somewhere is left alone.
 */
export function restoreFocus(to: Element | null = null) {
  const active = document.activeElement
  if (active && active !== document.body) return
  const target =
    to instanceof HTMLElement && to !== document.body && to.isConnected
      ? to
      : (document.querySelector<HTMLElement>('#conversations [aria-current=true]') ??
        document.querySelector<HTMLElement>('main'))
  target?.focus()
}
