import { describe, expect, it, vi } from 'vitest'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import { useSettings } from '@/stores/settings'
import { useUi } from '@/stores/ui'
import { click, control, press, region, settle, start, text } from './helpers'

const active = () => document.activeElement as HTMLElement
const keyOn = async (key: string, init: KeyboardEventInit = {}) => {
  active().dispatchEvent(
    new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init }),
  )
  await settle()
}
const rowButtons = () => [
  ...document.querySelectorAll<HTMLButtonElement>('[data-row] > button:not([role])'),
]
/** The focus follows after the next draw. */
const focused = (part: string) =>
  vi.waitFor(() => expect(active().getAttribute('aria-label')).toContain(part))

async function reply() {
  await press('j')
  await press('r')
  await useCompose().send()
  await settle()
}

describe('undo', () => {
  it('calls back a message with Z, not the action before it', async () => {
    await start()
    const mail = useMail()
    await press('j')
    const archived = mail.openId
    await press('e')
    await press('r')
    await useCompose().send()
    await settle()
    await press('z')
    expect(useCompose().draft).not.toBeNull()
    expect(useCompose().outbox).toHaveLength(0)
    expect(useUi().toasts.map((t) => t.text)).not.toContain('Sending')
    await vi.waitFor(() => expect(active().getAttribute('aria-label')).toBe('Message'))
    expect(mail.threads.some((t) => t.id === archived)).toBe(false)
  })

  it('stops offering to call a message back once it has left', async () => {
    await start()
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] })
    const ui = useUi()
    ui.offerUndo(() => {}, 10_000)
    vi.advanceTimersByTime(10_001)
    expect(ui.lastUndo).toBeNull()
    vi.useRealTimers()
  })

  it('keeps a toast while it is held, but not past the time to undo sending', async () => {
    await start()
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] })
    const ui = useUi()
    const held = ui.toast('Archived')
    const sending = ui.toast('Sending', { ms: 10_000, deadline: true })
    ui.hold(held)
    ui.hold(sending)
    vi.advanceTimersByTime(60_000)
    expect(ui.toasts.map((t) => t.id)).toEqual([held])
    ui.release(held)
    vi.advanceTimersByTime(6001)
    expect(ui.toasts).toHaveLength(0)
    vi.useRealTimers()
  })

  it('offers Undo in the command palette after sending', async () => {
    await start()
    await reply()
    await press('k', { ctrlKey: true, metaKey: true })
    expect(text()).toContain('Undo')
  })
})

describe('single-key shortcuts', () => {
  it('can be turned off, leaving the ones with Ctrl', async () => {
    await start()
    await press('j')
    const id = useMail().openId
    await useSettings().update({ singleKeyShortcuts: false })
    await settle()
    await press('e')
    await press('j')
    expect(useMail().openId).toBe(id)
    expect(useMail().threads.some((t) => t.id === id)).toBe(true)
    await press('k', { ctrlKey: true, metaKey: true })
    expect(document.querySelector('[role=listbox]')).not.toBeNull()
  })

  it('is a setting, and the shortcut sheet says so', async () => {
    await start()
    await press(',', { ctrlKey: true, metaKey: true })
    await click('General')
    await click('Single-key shortcuts')
    expect(useSettings().values.singleKeyShortcuts).toBe(false)
    await click('Shortcuts')
    expect(text()).toContain('Single-key shortcuts are turned off')
  })
})

describe('focus', () => {
  it('returns to the row after a reply is closed', async () => {
    await start()
    rowButtons()[0]!.focus()
    rowButtons()[0]!.click()
    await settle()
    const opener = active()
    await press('r')
    await click('Save and close')
    await vi.waitFor(() => expect(active()).toBe(opener))
  })

  it('moves with the selection, by J and by the arrows', async () => {
    await start()
    await press('j')
    await focused('Contract redline')
    await keyOn('ArrowDown')
    await focused('Invoice 2041')
    await keyOn('ArrowUp')
    await focused('Contract redline')
  })

  it('goes to the next conversation when the focused one is archived', async () => {
    await start()
    await press('j')
    await focused('Contract redline')
    await press('e')
    await focused('Invoice 2041')
  })

  it('makes the list one tab stop', async () => {
    await start()
    await press('j')
    await press('j')
    expect(rowButtons().filter((b) => b.tabIndex === 0)).toHaveLength(1)
    expect(
      rowButtons()
        .find((b) => b.tabIndex === 0)!
        .getAttribute('aria-current'),
    ).toBe('true')
  })

  it('goes back to the button when Tab leaves a menu', async () => {
    await start()
    await click(/All accounts/)
    await keyOn('Tab')
    expect(document.querySelector('[role=menu]')).toBeNull()
    expect(active().textContent).toContain('All accounts')
  })
})

describe('menus with a form', () => {
  it('reaches the form with Tab and leaves the arrows to the fields', async () => {
    await start()
    await press('j')
    await press('h')
    await keyOn('Tab')
    expect(active().getAttribute('aria-label')).toBe('Choose a date and time')
    await keyOn('ArrowDown')
    expect(active().getAttribute('aria-label')).toBe('Choose a date and time')
    await keyOn('Tab')
    expect(active().textContent).toContain('Snooze')
    await keyOn('Tab')
    expect(document.querySelector('[role=dialog]')).toBeNull()
    expect(active()).toBe(control('Snooze').element)
  })

  it('goes back from the form to the choices with Shift and Tab', async () => {
    await start()
    await press('j')
    await press('l')
    await keyOn('Tab')
    expect((active() as HTMLInputElement).type).toBe('checkbox')
    await keyOn('Tab', { shiftKey: true })
    expect(active().getAttribute('role')).toBe('menuitemradio')
  })
})

describe('inside a message', () => {
  it('says that shortcuts are paused there', async () => {
    await start()
    while (!document.querySelector('iframe')) await press('j')
    document.querySelector('iframe')!.focus()
    dispatchEvent(new Event('blur'))
    await vi.waitFor(() => expect(region('Reading pane').textContent).toContain('paused'))
    ;(document.querySelector('[aria-label="Search mail"]') as HTMLElement).focus()
    await vi.waitFor(() => expect(region('Reading pane').textContent).not.toContain('paused'))
  })
})
