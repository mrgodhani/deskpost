import { afterEach, describe, expect, it, vi } from 'vitest'
import { createSampleBackend } from '@/lib/sample/backend'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import { useSettings } from '@/stores/settings'
import { useUi } from '@/stores/ui'
import { click, control, elsewhere, press, region, settle, start, text } from './helpers'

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
    expect(text()).toMatch(/Single-key shortcuts are turned off\. Those with (⌘|Ctrl) still work\./)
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
    expect(active().getAttribute('aria-label')).toBe('Previous month')
    await keyOn('Tab')
    await keyOn('Tab')
    // Of all the days, only the chosen one is a stop.
    expect(active().hasAttribute('data-selected')).toBe(true)
    await keyOn('Tab')
    expect(active()).toBe(control('Time').element)
    await keyOn('ArrowDown')
    expect(active()).toBe(control('Time').element)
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
    await elsewhere(api, ids.slice(1, 3), { type: 'archive' })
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

describe('moving through the list without opening', () => {
  const row = (id: number) =>
    document.querySelector<HTMLElement>(`[data-id="${id}"] [data-row] > button`)!
  const box = (id: number) =>
    document.querySelector<HTMLElement>(`[data-id="${id}"] [role=checkbox]`)!
  /** A fresh inbox, with the focus on the row at this place. */
  async function at(place: number) {
    const { api } = await start()
    const mail = useMail()
    const ids = mail.threads.map((t) => t.id)
    row(ids[place]!).focus()
    await settle()
    return { api, mail, ids }
  }
  const unread = () => useMail().threads.filter((t) => t.unread).length
  const stops = () => rowButtons().filter((b) => b.tabIndex === 0)
  afterEach(() => void vi.unstubAllGlobals())

  it.each([
    ['X and Down', async () => (await keyOn('x'), await keyOn('ArrowDown'))],
    ['Space and Down', async () => (await keyOn(' '), await keyOn('ArrowDown'))],
  ])('selects ten rows with %s, and reads none', async (_keys, one) => {
    const { mail, ids } = await at(0)
    const before = unread()
    expect(before).toBeGreaterThan(0)
    // Until something is selected, Space opens a row, as it presses any button.
    await keyOn('x')
    await keyOn('ArrowDown')
    for (let i = 1; i < 10; i++) await one()
    expect([...mail.checked]).toEqual(ids.slice(0, 10))
    expect(active()).toBe(row(ids[10]!))
    expect(mail.openId).toBeNull()
    expect(unread()).toBe(before)
  })
  it('lets a row go with Space, once for a key that is held', async () => {
    const { mail, ids } = await at(0)
    await keyOn('x')
    await keyOn(' ', { repeat: true })
    expect([...mail.checked]).toEqual([ids[0]])
    await keyOn(' ')
    expect(mail.checked.size).toBe(0)
    expect(active()).toBe(row(ids[0]!))
  })
  it('leaves Space to the row until something is selected', async () => {
    const { mail } = await at(0)
    const event = new KeyboardEvent('keydown', { key: ' ', bubbles: true, cancelable: true })
    active().dispatchEvent(event)
    expect(event.defaultPrevented).toBe(false)
    expect(mail.checked.size).toBe(0)
  })
  it('leaves Space to the checkbox, which it presses anyway', async () => {
    const { mail, ids } = await at(0)
    await keyOn('x')
    box(ids[1]!).focus()
    const event = new KeyboardEvent('keydown', { key: ' ', bubbles: true, cancelable: true })
    active().dispatchEvent(event)
    expect(event.defaultPrevented).toBe(false)
    expect([...mail.checked]).toEqual([ids[0]])
  })
  it('keeps the message open while selecting, and opens with a click or Enter', async () => {
    const { mail, ids } = await at(0)
    await keyOn('j')
    expect(mail.openId).toBe(ids[0])
    await keyOn('x')
    await keyOn('ArrowDown')
    await keyOn('ArrowDown')
    expect(active()).toBe(row(ids[2]!))
    await keyOn('ArrowUp')
    expect(active()).toBe(row(ids[1]!))
    expect(mail.openId).toBe(ids[0])
    // What Enter does to a button.
    active().click()
    await settle()
    expect(mail.openId).toBe(ids[1])
    expect([...mail.checked]).toEqual([ids[0]])
  })
  it('opens with the arrows, J and K when nothing is selected', async () => {
    const { mail, ids } = await at(0)
    await keyOn('ArrowDown')
    expect(mail.openId).toBe(ids[1])
    await keyOn('j')
    expect(mail.openId).toBe(ids[2])
    await keyOn('k')
    expect(mail.openId).toBe(ids[1])
    await keyOn('ArrowUp')
    expect(mail.openId).toBe(ids[0])
  })
  it('still opens the next one with J beside the list while selecting', async () => {
    const { mail, ids } = await at(0)
    await keyOn('j')
    await keyOn('x')
    await keyOn('j')
    expect(mail.openId).toBe(ids[1])
  })
  it.each([{ ctrlKey: true }, { metaKey: true }])(
    'moves the focus alone with %s, and acts on the open one',
    async (held) => {
      const { api, mail, ids } = await at(0)
      await keyOn('ArrowDown', held)
      await keyOn('ArrowDown', held)
      await keyOn('ArrowUp', held)
      expect(active()).toBe(row(ids[1]!))
      expect(mail.openId).toBeNull()
      const apply = vi.spyOn(api, 'apply')
      await keyOn('e')
      expect(apply).not.toHaveBeenCalled()

      await keyOn('j')
      const open = mail.openId!
      await keyOn('ArrowDown', held)
      await keyOn('ArrowDown', held)
      apply.mockClear()
      await keyOn('e')
      expect(apply.mock.calls[0]).toEqual([[open], { type: 'archive' }])
    },
  )
  it('selects the row with the focus, and the open one from elsewhere', async () => {
    const { mail, ids } = await at(0)
    await keyOn('j')
    await keyOn('ArrowDown', { ctrlKey: true })
    await keyOn('x')
    expect([...mail.checked]).toEqual([ids[1]])
    region('Reading pane').querySelector<HTMLElement>('button')!.focus()
    await keyOn('x')
    expect([...mail.checked]).toEqual([ids[1], ids[0]])
  })
  it('offers to select the row in the palette too, and only with one to select', async () => {
    const { mail, ids } = await at(3)
    const offered = () =>
      [...document.querySelectorAll('[role=option]')].some((o) =>
        o.textContent!.includes('Select conversation'),
      )
    await keyOn('k', { ctrlKey: true })
    // A browser does this as the dialog opens.
    document.querySelector<HTMLElement>('dialog input')!.focus()
    await settle()
    expect(offered()).toBe(true)
    await click(/^Select conversation/)
    expect([...mail.checked]).toEqual([ids[3]])
    mail.checked = new Set()
    await settle()
    ;(control('Search mail').element as HTMLElement).focus()
    await press('k', { ctrlKey: true })
    expect(offered()).toBe(false)
  })
  it('stops Tab on the row that had the focus, or else on the open one', async () => {
    const { mail, ids } = await at(0)
    await keyOn('ArrowDown', { ctrlKey: true })
    await keyOn('ArrowDown', { ctrlKey: true })
    ;(control('Search mail').element as HTMLElement).focus()
    await settle()
    expect(stops()).toEqual([row(ids[2]!)])
    await mail.open(ids[5]!)
    await settle()
    expect(stops()).toEqual([row(ids[5]!)])
    await mail.apply({ type: 'archive' }, { ids: [ids[2]!] })
    await settle()
    expect(stops()).toHaveLength(1)
  })
  it('stays at the ends of the list', async () => {
    const { mail, ids } = await at(0)
    await keyOn('x')
    await keyOn('ArrowUp')
    expect(active()).toBe(row(ids[0]!))
    expect([...mail.checked]).toEqual([ids[0]])
  })
  it('selects as well with the arrows while Shift is held', async () => {
    const { mail, ids } = await at(2)
    const before = unread()
    await keyOn('ArrowDown', { shiftKey: true })
    expect([...mail.checked]).toEqual([ids[2], ids[3]])
    expect(active()).toBe(row(ids[3]!))
    await keyOn('ArrowDown', { shiftKey: true })
    expect([...mail.checked]).toEqual(ids.slice(2, 5))
    // A way back only adds, and goes on past the start.
    for (let i = 0; i < 6; i++) await keyOn('ArrowUp', { shiftKey: true })
    expect(new Set(mail.checked)).toEqual(new Set(ids.slice(0, 5)))
    expect(active()).toBe(row(ids[0]!))
    expect(mail.openId).toBeNull()
    expect(unread()).toBe(before)
  })
  it('selects with Shift and the arrows in one column too', async () => {
    vi.stubGlobal('innerWidth', 640)
    const { mail, ids } = await at(1)
    await keyOn('ArrowDown', { shiftKey: true })
    expect([...mail.checked]).toEqual([ids[1], ids[2]])
    expect(mail.openId).toBeNull()
  })
})

describe('keys while a reply is being worked out', () => {
  /** The sample mailbox, with the answers about replies held back from `hold()` until `go()`. */
  async function slow() {
    const waiting: (() => void)[] = []
    let held = false
    const sample = createSampleBackend(Date.now())
    const { api } = await start({
      reply: async (message, kind, body) => {
        if (held) await new Promise<void>((done) => waiting.push(done))
        return sample.reply(message, kind, body)
      },
    })
    await press('j')
    const mail = useMail()
    return {
      api,
      mail,
      compose: useCompose(),
      open: mail.openId!,
      hold: () => (held = true),
      /** Lets the answers go, the first one asked for first unless `order` says otherwise. */
      go: async (order: (list: (() => void)[]) => (() => void)[] = (list) => list) => {
        held = false
        for (const done of order(waiting.splice(0))) {
          done()
          await settle()
        }
      },
    }
  }

  it('leaves the conversation in place when E follows R, and opens the reply', async () => {
    const { mail, compose, open, hold, go } = await slow()
    hold()
    await press('r')
    await press('e')
    expect(mail.openId).toBe(open)
    await go()
    expect(mail.openId).toBe(open)
    expect(mail.threads.some((t) => t.id === open)).toBe(true)
    expect(compose.draft?.kind).toBe('reply')
    expect(mail.detail!.messages.map((m) => m.id)).toContain(compose.draft!.sourceMessageId)
    await press('e')
    expect(mail.openId).not.toBe(open)
  })

  it('opens one reply, to all, when A follows R, and saves no other draft', async () => {
    const { api, compose, hold, go } = await slow()
    const save = vi.spyOn(api, 'saveDraft')
    const before = await api.drafts()
    hold()
    await press('r')
    await press('a')
    // The answer to the key pressed last is the first to arrive.
    await go((list) => list.reverse())
    expect(compose.draft?.kind).toBe('replyAll')
    expect(save).not.toHaveBeenCalled()
    expect(await api.drafts()).toEqual(before)
  })

  it('forwards when F follows R', async () => {
    const { api, compose, hold, go } = await slow()
    const before = await api.drafts()
    hold()
    await press('r')
    await press('f')
    expect(compose.draft?.kind).toBe('forward')
    expect(compose.pending).toBe(false)
    await go()
    expect(compose.draft?.kind).toBe('forward')
    expect(await api.drafts()).toEqual(before)
  })

  it('opens no reply in a conversation that was left meanwhile', async () => {
    const { mail, compose, open, hold, go } = await slow()
    hold()
    await press('r')
    expect(compose.pending).toBe(true)
    await press('Escape')
    expect(mail.openId).toBeNull()
    expect(compose.pending).toBe(false)
    // The keys work again, although the answer never came.
    await press('j')
    await press('j')
    expect(mail.openId).not.toBe(open)
    await go()
    expect(compose.draft).toBeNull()
  })

  it('gives way to a message that was started meanwhile', async () => {
    const { compose, hold, go } = await slow()
    hold()
    await press('r')
    await click('New message')
    expect(compose.draft?.kind).toBe('new')
    await go()
    expect(compose.draft?.kind).toBe('new')
  })

  it('takes keys again after a reply could not be worked out', async () => {
    const { mail, compose, open } = await start({
      reply: () => Promise.reject(new Error('No reply')),
    }).then(async () => {
      await press('j')
      return { mail: useMail(), compose: useCompose(), open: useMail().openId! }
    })
    await press('r')
    expect(text()).toContain('No reply')
    expect(compose.draft).toBeNull()
    expect(compose.pending).toBe(false)
    await press('e')
    expect(mail.openId).not.toBe(open)
  })

  it('still opens the command palette', async () => {
    const { hold } = await slow()
    hold()
    await press('r')
    await press('k', { ctrlKey: true, metaKey: true })
    expect(useUi().palette).toBe(true)
  })

  it('names the reply button after the conversation that is open, not one left behind', async () => {
    const { hold, go } = await slow()
    const name = () => document.querySelector('button.field')!.textContent!.trim()
    const first = name()
    expect(first).toMatch(/^Reply to /)
    await press('j')
    const second = name()
    expect(second).not.toBe(first)
    hold()
    await press('k')
    await press('j')
    expect(name()).toBe('Reply')
    // The answer for the conversation that was left comes after the one for this one.
    await go((list) => list.reverse())
    expect(name()).toBe(second)
  })
})
