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

describe('focus while selecting', () => {
  const refused = { code: 'internal', message: 'The list is out of reach.', retryable: true }
  const bar = () => region('Actions for selected conversations')
  const row = (id: number) =>
    document.querySelector<HTMLElement>(`[data-id="${id}"] [data-row] > button`)!
  const box = (id: number) =>
    document.querySelector<HTMLElement>(`[data-id="${id}"] [role=checkbox]`)!
  async function select(...at: number[]) {
    const { api } = await start()
    const mail = useMail()
    const ids = mail.threads.map((t) => t.id)
    at.forEach((i) => mail.toggle(ids[i]!))
    await settle()
    return { api, mail, ids }
  }

  it.each([
    ['Archive', [1, 2], 3],
    ['Delete', [0], 1],
    ['Mark as junk', [2, 5], 3],
    ['Archive', [14, 15], 13],
  ])('goes to the row that takes the place (%s, rows %s)', async (name, at, next) => {
    const { ids } = await select(...at)
    const button = control(name, bar()).element as HTMLElement
    button.focus()
    button.click()
    await vi.waitFor(() => expect(active()).toBe(row(ids[next]!)))
  })
  it('goes there from the menus of the bar', async () => {
    const { ids } = await select(1)
    await press('h')
    await click(/^Tomorrow morning/)
    await vi.waitFor(() => expect(active()).toBe(row(ids[2]!)))
  })
  it('goes there when a refresh drops everything selected', async () => {
    const { api, mail, ids } = await select(1, 2)
    ;(control('Snooze', bar()).element as HTMLElement).focus()
    await api.apply(ids.slice(1, 3), { type: 'archive' })
    await vi.waitFor(() => expect(mail.checked.size).toBe(0))
    await vi.waitFor(() => expect(active()).toBe(row(ids[3]!)))
  })
  it('goes there after deleting for good', async () => {
    const { mail, ids } = await select()
    await mail.apply({ type: 'delete' }, { ids: ids.slice(0, 3) })
    mail.go('trash')
    await settle()
    const [first, second] = mail.threads.map((t) => t.id)
    mail.toggle(first!)
    await settle()
    const ask = control('Delete for good', bar()).element as HTMLElement
    ask.focus()
    ask.click()
    await settle()
    await click('Delete for good', document.querySelector('dialog')!)
    await vi.waitFor(() => expect(active()).toBe(row(second!)))
  })
  it('goes to the reading pane when no row is left', async () => {
    const { mail } = await select()
    mail.toggleAll()
    await settle()
    const button = control('Archive', bar()).element as HTMLElement
    button.focus()
    button.click()
    await settle()
    expect(mail.threads).toHaveLength(0)
    expect(active()).toBe(region('Reading pane'))
  })
  it('goes to the list itself in one column when no row is left', async () => {
    vi.stubGlobal('innerWidth', 640)
    const { mail } = await select()
    mail.toggleAll()
    await settle()
    const button = control('Archive', bar()).element as HTMLElement
    button.focus()
    button.click()
    await settle()
    expect(active()).toBe(region('Conversations'))
    vi.unstubAllGlobals()
  })
  it.each(['Clear', 'Escape'])('goes to the row last selected (%s)', async (way) => {
    const { mail, ids } = await select(1, 4)
    const button = control(way === 'Clear' ? 'Clear' : 'Favourite', region('Conversations'))
    ;(button.element as HTMLElement).focus()
    if (way === 'Clear') await click('Clear')
    else await keyOn('Escape')
    expect(mail.checked.size).toBe(0)
    expect(active()).toBe(row(ids[4]!))
  })
  it('stays on the bar when the mail stays', async () => {
    await select(1, 2)
    for (const name of [/avourite/, /^Mark as (un)?read$/]) {
      const button = control(name, bar()).element as HTMLElement
      button.focus()
      button.click()
      await settle()
      expect(active()).toBe(button)
    }
  })
  it('stays on the action when it turns into another one', async () => {
    const { api, mail, ids } = await select()
    await api.apply([ids[0]!], { type: 'snooze', until: Date.now() + 86_400_000 })
    mail.filter({ search: 'e' })
    await settle()
    mail.toggle(ids[0]!)
    await settle()
    const back = control('Bring back now', bar()).element as HTMLElement
    back.focus()
    back.click()
    await settle()
    expect(active()).toBe(control('Snooze', bar()).element)
  })
  it('stays in the message and in a reply', async () => {
    const { mail, ids } = await select(1, 2)
    await mail.open(ids[0]!)
    await press('r')
    const body = control('Message').element
    expect(active()).toBe(body)
    await mail.apply({ type: 'archive' })
    await settle()
    expect(active()).toBe(body)
    mail.toggle(ids[4]!)
    await useCompose().close()
    await settle()
    const reply = control('Reply', region('Conversation actions')).element as HTMLElement
    reply.focus()
    await press('Escape')
    expect(mail.checked.size).toBe(0)
    expect(active()).toBe(reply)
  })
  it('finds a place when the message it was in is taken away', async () => {
    const { mail, ids } = await select(0, 1)
    await mail.open(ids[0]!)
    await settle()
    ;(control(/^Reply to /, region('Reading pane')).element as HTMLElement).focus()
    await mail.apply({ type: 'archive' })
    await settle()
    expect(active()).toBe(region('Reading pane'))
  })
  it('finds a place when the button it was on gives way to the bar', async () => {
    const { mail, ids } = await select()
    await mail.open(ids[0]!)
    await settle()
    ;(control('Archive', region('Conversation actions')).element as HTMLElement).focus()
    await press('x')
    expect(region('Conversation actions').contains(active())).toBe(true)
  })
  it.each(['Unread', 'Search mail'])('finds a place when the header goes (%s)', async (name) => {
    const { mail, ids } = await select()
    await mail.open(ids[2]!)
    await settle()
    ;(control(name).element as HTMLElement).focus()
    mail.toggle(ids[2]!)
    await settle()
    expect(active()).toBe(row(ids[2]!))
  })
  it.each([0, 2])('finds a place after trying again (%s selected)', async (count) => {
    const { api, ids } = await select(...[1, 2].slice(0, count))
    const threads = api.threads
    api.threads = () => Promise.reject(refused)
    row(ids[1]!).focus()
    await useMail().refresh()
    await settle()
    expect(active().textContent!.trim()).toBe('Try again')
    // Chromium takes the focus off a button that is disabled while it loads.
    active().addEventListener('click', () => active().blur())
    active().click()
    await vi.waitFor(() => expect(active().textContent!.trim()).toBe('Try again'))
    api.threads = threads
    active().click()
    await vi.waitFor(() => expect(active().closest('[data-row]')).not.toBeNull())
  })
  it('goes to what is clicked, which WebKit does not do by itself', async () => {
    const { mail, ids } = await select()
    box(ids[3]!).click()
    await settle()
    expect(active()).toBe(box(ids[3]!))
    ;(control(/avourite/, bar()).element as HTMLElement).click()
    await settle()
    expect(active()).toBe(control(/avourite/, bar()).element)
    row(ids[5]!).click()
    await settle()
    expect(mail.openId).toBe(ids[5])
    expect(active()).toBe(row(ids[5]!))
  })
})

describe('the focus after a message at the bottom', () => {
  it.each(['Undo', 'Dismiss'])('has a place when %s was pressed with a key', async (name) => {
    await start()
    const mail = useMail()
    await mail.apply({ type: 'archive' }, { ids: [mail.threads[0]!.id] })
    await settle()
    const pressed = control(name)
    ;(pressed.element as HTMLElement).focus()
    await pressed.trigger('click')
    await settle()
    expect(pressed.element.isConnected).toBe(false)
    expect(document.activeElement).not.toBe(document.body)
  })
  // The browser moves the focus when the pointer goes down, unless it is told not to.
  it.each(['Undo', 'Dismiss'])('stays where it was when %s is clicked', async (name) => {
    await start()
    const mail = useMail()
    await mail.apply({ type: 'archive' }, { ids: [mail.threads[0]!.id] })
    await settle()
    const down = new MouseEvent('mousedown', { bubbles: true, cancelable: true })
    control(name).element.dispatchEvent(down)
    expect(down.defaultPrevented).toBe(true)
  })
})
