import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Backend } from '@/lib/api'
import { localInput } from '@/lib/snooze'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import { useSettings } from '@/stores/settings'
import { click, control, elsewhere, region, press, settle, start } from './helpers'

/** Which system it is, so that one file can test both. */
const system = vi.hoisted(() => ({ mac: false }))
vi.mock('@/lib/commands', async (original) => ({
  ...(await original<typeof import('@/lib/commands')>()),
  get isMac() {
    return system.mac
  },
}))

const DAY = 86_400_000

beforeEach(() => void (system.mac = false))
afterEach(() => void vi.unstubAllGlobals())

const active = () => document.activeElement as HTMLElement
const row = (id: number) => document.querySelector<HTMLElement>(`[data-id="${id}"] [data-row]`)!
const button = (id: number) => row(id).querySelector<HTMLElement>(':scope > button')!
const box = (id: number) => row(id).querySelector<HTMLElement>('[role=checkbox]')!

/** Starts in the inbox with the rows at these places selected. */
async function select(...at: number[]) {
  const { api } = await start()
  const mail = useMail()
  const ids = mail.threads.map((t) => t.id)
  at.forEach((i) => mail.toggle(ids[i]!))
  await settle()
  return { api, mail, ids, ticked: at.map((i) => ids[i]!) }
}

const menus = () => [...document.querySelectorAll<HTMLElement>('[role=menu]')]
const menu = () => {
  const [first] = menus()
  if (!first) throw new Error('No menu is open')
  return first
}
const items = () => [...menu().querySelectorAll<HTMLElement>('button[role=menuitem]')]
/** What an item says, without the key that stands after it. */
const label = (item: Element) => {
  const copy = item.cloneNode(true) as Element
  copy.querySelectorAll('kbd').forEach((k) => k.remove())
  return copy.textContent!.replace(/\s+/g, ' ').trim()
}
/** The items in their order, with a line between the groups. */
const offered = () =>
  [...menu().querySelectorAll('button[role=menuitem], [role=separator]')].map((el) =>
    el.getAttribute('role') === 'separator' ? '|' : label(el),
  )
/** What stands above the first item. */
const heading = () => {
  const range = document.createRange()
  range.setStart(menu(), 0)
  range.setEndBefore(items()[0]!)
  return range.toString().replace(/\s+/g, ' ').trim()
}
/** The rows with an outline, because a menu is open for them. */
const outlined = () =>
  [...document.querySelectorAll('[data-row][data-menu]')].map((el) =>
    Number(el.closest<HTMLElement>('[data-id]')!.dataset.id),
  )

/** The pointer goes down first, which closes a menu that is open elsewhere. */
async function rightClick(on: Element, init: MouseEventInit = {}) {
  on.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, button: 2 }))
  const event = new MouseEvent('contextmenu', {
    bubbles: true,
    cancelable: true,
    button: 2,
    clientX: 200,
    clientY: 120,
    ...init,
  })
  on.dispatchEvent(event)
  await settle()
  return event
}
/** Presses a key on what has the focus. */
async function key(name: string, init: KeyboardEventInit = {}) {
  const event = new KeyboardEvent('keydown', {
    key: name,
    bubbles: true,
    cancelable: true,
    ...init,
  })
  active().dispatchEvent(event)
  await settle()
  return event
}
async function choose(name: string) {
  const item = items().find((el) => label(el) === name)
  if (!item) throw new Error(`No item named ${name}`)
  item.click()
  await settle()
}
/** The focus can come a frame later, and has to stay then. */
async function placed() {
  await vi.waitFor(() => expect(active()).not.toBe(document.body))
  await new Promise(requestAnimationFrame)
  await settle()
  expect(active()).not.toBe(document.body)
  expect(active().isConnected).toBe(true)
}
/** Moves mail on another device, and waits until the list has heard of it. */
async function moveElsewhere(api: Backend, id: number) {
  await elsewhere(api, [id], { type: 'archive' })
  await vi.waitFor(() => expect(useMail().threads.some((t) => t.id === id)).toBe(false))
  await settle()
}

describe('clicks on a row', () => {
  const press = async (on: HTMLElement, held: MouseEventInit) => {
    on.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, ...held }))
    await settle()
  }
  const parts = [
    ['the row', button],
    ['its checkbox', box],
  ] as const

  it.each(parts)('select with Cmd on a Mac (%s)', async (_part, part) => {
    system.mac = true
    const { mail, ids } = await select()
    await press(part(ids[2]!), { metaKey: true })
    expect([...mail.checked]).toEqual([ids[2]])
    expect(mail.openId).toBeNull()
  })
  // WebKit sends a click after the one that asks for the menu.
  it.each(parts)('do nothing with Ctrl on a Mac (%s)', async (_part, part) => {
    system.mac = true
    const { mail, ids, ticked } = await select(4)
    await press(part(ids[2]!), { ctrlKey: true })
    await press(part(ids[4]!), { ctrlKey: true })
    expect([...mail.checked]).toEqual(ticked)
    expect(mail.openId).toBeNull()
  })
  it('do nothing with Ctrl on a Mac in one column, where a click selects', async () => {
    system.mac = true
    vi.stubGlobal('innerWidth', 640)
    const { mail, ids, ticked } = await select(4)
    await press(button(ids[2]!), { ctrlKey: true })
    expect([...mail.checked]).toEqual(ticked)
    await press(button(ids[2]!), {})
    expect([...mail.checked]).toEqual([...ticked, ids[2]])
  })
  it.each(parts)('select with Ctrl elsewhere (%s)', async (_part, part) => {
    const { mail, ids } = await select()
    await press(part(ids[2]!), { ctrlKey: true })
    expect([...mail.checked]).toEqual([ids[2]])
    expect(mail.openId).toBeNull()
  })
})

describe('the menu of one conversation', () => {
  const ONE = 'Actions for this conversation'
  const ONLY = 'This conversation only'
  const reply = ['Reply', 'Reply all', 'Forward', '|']
  const bar = () => region('Actions for selected conversations')
  /** Moves some mail to a folder and shows it. The first of it is unread and no favourite. */
  async function folder(place: 'archive' | 'trash' | 'junk' | 'snoozed') {
    const all = await select()
    const some = all.ids.slice(1, 5)
    await all.api.apply(
      some,
      {
        archive: { type: 'archive' },
        trash: { type: 'delete' },
        junk: { type: 'junk' },
        snoozed: { type: 'snooze', until: Date.now() + DAY },
      }[place] as Parameters<Backend['apply']>[1],
    )
    all.mail.go(place)
    await settle()
    return { ...all, some }
  }

  it.each([
    ['a right click', false, (id: number) => rightClick(button(id))],
    ['Shift+F10', false, (id: number) => (button(id).focus(), key('F10', { shiftKey: true }))],
    [
      'Shift+F10 on a Mac',
      true,
      (id: number) => (button(id).focus(), key('F10', { shiftKey: true })),
    ],
    ['the Menu key', false, (id: number) => (button(id).focus(), key('ContextMenu'))],
  ])('opens with %s and changes nothing', async (_way, mac, ask) => {
    system.mac = mac
    const { api, mail, ids } = await select()
    const apply = vi.spyOn(api, 'apply')
    const id = mail.threads.find((t) => t.unread)!.id
    const event = await ask(id)
    expect(event.defaultPrevented).toBe(true)
    expect(menus()).toHaveLength(1)
    expect(menu().getAttribute('aria-label')).toBe(ONE)
    expect(heading()).toBe('')
    await vi.waitFor(() => expect(active()).toBe(items()[0]))
    expect(outlined()).toEqual([id])
    expect(apply).not.toHaveBeenCalled()
    expect(mail.threads.find((t) => t.id === id)!.unread).toBe(true)
    expect(mail.openId).toBeNull()
    expect(mail.checked.size).toBe(0)
    expect(mail.threads.map((t) => t.id)).toEqual(ids)
  })
  it('stays open and selects nothing when a click follows, as on a Mac', async () => {
    system.mac = true
    const { mail, ids } = await select()
    await rightClick(button(ids[1]!), { button: 0, ctrlKey: true })
    button(ids[1]!).dispatchEvent(new MouseEvent('click', { bubbles: true, ctrlKey: true }))
    await settle()
    expect(menus()).toHaveLength(1)
    expect(outlined()).toEqual([ids[1]])
    expect(mail.checked.size).toBe(0)
    expect(mail.openId).toBeNull()
  })
  it('opens where the pointer is', async () => {
    const { ids } = await select()
    const left = () => parseFloat(menu().style.left)
    await rightClick(button(ids[1]!), { clientX: 100 })
    const first = left()
    await rightClick(button(ids[1]!), { clientX: 300 })
    expect(left() - first).toBe(200)
  })
  it.each([
    ['the row', button],
    ['its checkbox', box],
  ])('gives the focus back with Escape and keeps the selection (from %s)', async (_what, part) => {
    const { mail, ids, ticked } = await select(2, 3)
    part(ids[1]!).focus()
    await key('F10', { shiftKey: true })
    expect(menu().getAttribute('aria-label')).toBe(ONLY)
    expect(menu().contains(active())).toBe(true)
    await key('Escape')
    expect(menus()).toHaveLength(0)
    expect(outlined()).toEqual([])
    await vi.waitFor(() => expect(row(ids[1]!).contains(active())).toBe(true))
    expect([...mail.checked]).toEqual(ticked)
  })
  it('gives the focus to the row with Escape after a right click', async () => {
    const { ids } = await select()
    await rightClick(row(ids[3]!))
    await key('Escape')
    await vi.waitFor(() => expect(active()).toBe(button(ids[3]!)))
  })
  it('moves to another row with a right click there', async () => {
    const { api, ids } = await select()
    await rightClick(button(ids[1]!))
    await rightClick(button(ids[4]!))
    expect(menus()).toHaveLength(1)
    expect(outlined()).toEqual([ids[4]])
    await vi.waitFor(() => expect(menu().contains(active())).toBe(true))
    const apply = vi.spyOn(api, 'apply')
    await choose('Archive')
    expect(apply.mock.calls).toEqual([[[ids[4]], { type: 'archive' }]])
  })
  it('closes when the list is scrolled, and the focus has a place', async () => {
    const { ids } = await select()
    await rightClick(button(ids[1]!))
    region('Conversations').querySelector('ul')!.parentElement!.dispatchEvent(new Event('scroll'))
    await settle()
    expect(menus()).toHaveLength(0)
    expect(outlined()).toEqual([])
    await placed()
  })

  const rest = ['|', 'Favourite', 'Mark as read', 'Change category', '|', 'Select']
  it('offers what applies in the inbox', async () => {
    const { ids } = await select()
    await rightClick(button(ids[1]!))
    expect(offered()).toEqual([
      ...reply,
      ...['Archive', 'Delete', 'Mark as junk', 'Snooze'],
      ...rest,
    ])
  })
  it.each([
    // Only mail in the inbox can be snoozed.
    ['archive', ['Move to Inbox', 'Delete', 'Mark as junk']],
    ['trash', ['Move to Inbox', 'Delete for good']],
    ['junk', ['Move to Inbox', 'Delete for good']],
    ['snoozed', ['Archive', 'Delete', 'Mark as junk', 'Bring back now']],
  ] as const)('offers what applies in a folder (%s)', async (place, actions) => {
    const { some } = await folder(place)
    await rightClick(button(some[0]!))
    expect(offered()).toEqual([...reply, ...actions, ...rest])
  })

  it('takes only its row while others are selected', async () => {
    const { api, mail, ids, ticked } = await select(2, 3, 4)
    await rightClick(button(ids[1]!))
    expect(menu().getAttribute('aria-label')).toBe(ONLY)
    expect(heading()).toBe(ONLY)
    expect(items().map(label)).not.toContain(ONLY)
    expect(outlined()).toEqual([ids[1]])
    const apply = vi.spyOn(api, 'apply')
    await choose('Archive')
    expect(apply.mock.calls).toEqual([[[ids[1]], { type: 'archive' }]])
    expect(mail.threads.map((t) => t.id)).toEqual(ids.filter((id) => id !== ids[1]))
    expect([...mail.checked]).toEqual(ticked)
    expect(outlined()).toEqual([])
    await vi.waitFor(() => expect(active()).toBe(button(ids[2]!)))
  })
  it('leaves the conversation open that is open', async () => {
    const { api, mail, ids } = await select()
    await mail.open(ids[0]!)
    await settle()
    const apply = vi.spyOn(api, 'apply')
    await rightClick(button(ids[2]!))
    await choose('Archive')
    expect(mail.openId).toBe(ids[0])
    expect(apply.mock.calls).toEqual([[[ids[2]], { type: 'archive' }]])
  })
  it('selects its row, and lets the selection go', async () => {
    const { mail, ids, ticked } = await select(3)
    await rightClick(button(ids[1]!))
    expect(offered().at(-1)).toBe('Select')
    await choose('Select')
    expect([...mail.checked]).toEqual([...ticked, ids[1]])
    await placed()
    mail.toggle(ids[3]!)
    await settle()
    await rightClick(button(ids[1]!))
    expect(menu().getAttribute('aria-label')).toBe(ONE)
    expect(heading()).toBe('')
    expect(offered().at(-1)).toBe('Clear selection')
    await choose('Clear selection')
    expect(mail.checked.size).toBe(0)
    await placed()
  })
  it('goes by its own row, not by the open or the selected one', async () => {
    const { api, mail } = await select()
    // The open one and the selected one are both favourites, and both read.
    const [open, other] = mail.threads.filter((t) => t.favourite).map((t) => t.id)
    await mail.open(open!)
    mail.toggle(other!)
    await settle()
    const unread = mail.threads.find((t) => t.unread && !t.favourite)!.id
    const read = mail.threads.find((t) => !t.unread && !t.favourite)!.id
    const apply = vi.spyOn(api, 'apply')
    const says = async (id: number, wanted: string) => {
      await rightClick(button(id))
      expect(offered()).toContain(wanted)
      await choose(wanted)
      await placed()
      return apply.mock.calls.at(-1)
    }
    expect(await says(unread, 'Mark as read')).toEqual([[unread], { type: 'markRead' }])
    expect(await says(unread, 'Mark as unread')).toEqual([[unread], { type: 'markUnread' }])
    expect(await says(read, 'Mark as unread')).toEqual([[read], { type: 'markUnread' }])
    expect(await says(read, 'Favourite')).toEqual([[read], { type: 'favourite' }])
    expect(await says(read, 'Remove from Favourites')).toEqual([[read], { type: 'unfavourite' }])
    expect(apply).toHaveBeenCalledTimes(5)
    expect(mail.openId).toBe(open)
    expect([...mail.checked]).toEqual([other])
  })
  it('brings back what is snoozed', async () => {
    const { api, some } = await folder('snoozed')
    const apply = vi.spyOn(api, 'apply')
    await rightClick(button(some[1]!))
    await choose('Bring back now')
    expect(apply.mock.calls).toEqual([[[some[1]], { type: 'unsnooze' }]])
    await vi.waitFor(() => expect(active()).toBe(button(some[2]!)))
  })
  it.each(['trash', 'junk'] as const)('moves mail back to the inbox (%s)', async (place) => {
    const { api, some } = await folder(place)
    const apply = vi.spyOn(api, 'apply')
    await rightClick(button(some[1]!))
    await choose('Move to Inbox')
    expect(apply.mock.calls).toEqual([[[some[1]], { type: 'moveToInbox' }]])
    await placed()
  })

  describe('before it deletes for good', () => {
    const dialog = () => document.querySelector('dialog')
    async function ask(others: 'selected' | 'open') {
      const all = await folder('trash')
      const { api, mail, some } = all
      if (others === 'open') await mail.open(some[0]!)
      else some.slice(0, 2).forEach(mail.toggle)
      await settle()
      const [open, ticked] = [mail.openId, [...mail.checked]]
      const apply = vi.spyOn(api, 'apply')
      await rightClick(button(some[2]!))
      expect(items().find((el) => label(el) === 'Delete for good')!.className).toContain('danger')
      await choose('Delete for good')
      expect(menus()).toHaveLength(0)
      expect(dialog()!.textContent).toContain('1 conversation will be removed')
      expect(apply).not.toHaveBeenCalled()
      return { ...all, apply, open, ticked }
    }
    const answer = async (name: string) => {
      const it = control(name, dialog()!).element as HTMLElement
      it.focus()
      it.click()
      await settle()
      expect(dialog()).toBeNull()
    }

    it.each(['selected', 'open'] as const)(
      'asks, and takes only its row while others are %s',
      async (others) => {
        const { mail, some, apply, open, ticked } = await ask(others)
        await answer('Delete for good')
        expect(apply.mock.calls).toEqual([[[some[2]], { type: 'deleteForever' }]])
        expect(mail.threads.map((t) => t.id)).toEqual(some.filter((id) => id !== some[2]))
        expect(mail.openId).toBe(open)
        expect([...mail.checked]).toEqual(ticked)
        await placed()
      },
    )
    it('asks, and does nothing when the mail is kept', async () => {
      const { mail, some, apply, ticked } = await ask('selected')
      await answer('Keep')
      expect(apply).not.toHaveBeenCalled()
      expect(mail.threads.map((t) => t.id)).toEqual(some)
      expect([...mail.checked]).toEqual(ticked)
      await placed()
    })
  })

  it('shows the keys, unless they are switched off', async () => {
    const { ids } = await select()
    const keys = () =>
      Object.fromEntries(
        items().map((el) => [label(el), [...el.querySelectorAll('kbd')].map((k) => k.textContent)]),
      )
    await rightClick(button(ids[1]!))
    expect(keys()).toMatchObject({ Reply: ['R'], Archive: ['E'], Snooze: ['H'] })
    await key('Escape')
    await useSettings().update({ singleKeyShortcuts: false })
    await settle()
    await rightClick(button(ids[1]!))
    expect(offered()).toContain('Archive')
    expect(menu().querySelectorAll('kbd')).toHaveLength(0)
  })

  it("leaves the system's own menu in the search field and the message", async () => {
    const { mail, ids } = await select()
    await mail.open(ids[0]!)
    await settle()
    const search = control('Search mail').element as HTMLElement
    const pane = region('Reading pane')
    for (const place of [search, pane, pane.querySelector('[id^=message-]')!]) {
      expect((await rightClick(place)).defaultPrevented).toBe(false)
      expect(menus()).toHaveLength(0)
    }
    search.focus()
    expect((await key('F10', { shiftKey: true })).defaultPrevented).toBe(false)
    expect((await key('ContextMenu')).defaultPrevented).toBe(false)
    expect(menus()).toHaveLength(0)
  })
  it("keeps the system's menu off the selection bar, and opens none there", async () => {
    await select(1, 2)
    for (const place of [
      control('Select all shown').element,
      bar(),
      bar().querySelector('button')!,
    ]) {
      expect((await rightClick(place)).defaultPrevented).toBe(true)
      expect(menus()).toHaveLength(0)
      expect(outlined()).toEqual([])
    }
  })
  it("keeps the system's menu off itself", async () => {
    const { ids } = await select()
    await rightClick(button(ids[1]!))
    expect((await rightClick(items()[1]!)).defaultPrevented).toBe(true)
    expect(menus()).toHaveLength(1)
    expect(outlined()).toEqual([ids[1]])
  })

  it('closes when a refresh has dropped its row, and acts on nothing else', async () => {
    const { api, mail, ids, ticked } = await select(3, 4)
    const apply = vi.spyOn(api, 'apply')
    await rightClick(button(ids[1]!))
    await moveElsewhere(api, ids[1]!)
    expect(menus()).toHaveLength(0)
    expect(outlined()).toEqual([])
    expect(apply.mock.calls).toEqual([[[ids[1]], { type: 'archive' }]])
    expect([...mail.checked]).toEqual(ticked)
    await vi.waitFor(() => expect(active()).toBe(button(ids[2]!)))
    // It works again for the next one.
    await rightClick(button(ids[2]!))
    expect(outlined()).toEqual([ids[2]])
  })
  it('closes when the list cannot be shown', async () => {
    const { api, mail, ids } = await select()
    await rightClick(button(ids[1]!))
    api.threads = async () => {
      throw { code: 'internal', message: 'The list is out of reach.', retryable: true }
    }
    await mail.refresh()
    await settle()
    expect(mail.listError).toBeTruthy()
    expect(menus()).toHaveLength(0)
    await placed()
    expect(active().textContent).toContain('Try again')
  })
  it.each([
    ['let go', (mail: ReturnType<typeof useMail>) => (mail.checked = new Set())],
    ['made larger', (mail: ReturnType<typeof useMail>) => mail.toggle(mail.threads[1]!.id)],
  ])('acts on its row after the selection was %s', async (_what, change) => {
    const { api, mail, ids } = await select(3, 4)
    await rightClick(button(ids[1]!))
    change(mail)
    await settle()
    expect(menu().getAttribute('aria-label')).toBe(ONLY)
    expect(outlined()).toEqual([ids[1]])
    const apply = vi.spyOn(api, 'apply')
    await choose('Archive')
    expect(apply.mock.calls).toEqual([[[ids[1]], { type: 'archive' }]])
    await placed()
  })

  it.each([
    ['Archive', 'archive', 2],
    ['Delete', 'delete', 2],
    ['Mark as junk', 'junk', 2],
    ['Favourite', 'favourite', 1],
    ['Mark as read', 'markRead', 1],
  ])('leaves the focus on a row after %s', async (name, type, next) => {
    const { api, ids } = await select()
    const apply = vi.spyOn(api, 'apply')
    await rightClick(button(ids[1]!))
    await choose(name)
    expect(apply.mock.calls).toEqual([[[ids[1]], { type }]])
    await placed()
    await vi.waitFor(() => expect(active()).toBe(button(ids[next]!)))
  })
})

describe('the menu of several conversations, and what it leads to', () => {
  /** Opens the menu on the middle one of three selected rows. */
  async function three() {
    const all = await select(1, 2, 4)
    await rightClick(button(all.ids[2]!))
    return all
  }
  const pickTime = () => click(/^Tomorrow morning/, region('Snooze until'))
  const pickCategory = () => click('Travel', region('Category'))
  const forms = [
    ['Snooze', 'Snooze until', pickTime, 'snooze'],
    ['Change category', 'Category', pickCategory, 'categorize'],
  ] as const

  it('is named after them and offers what applies to all', async () => {
    const { ticked } = await three()
    expect(menu().getAttribute('aria-label')).toBe('3 conversations')
    expect(heading()).toBe('3 conversations')
    expect(items().map(label)).not.toContain('3 conversations')
    await vi.waitFor(() => expect(active()).toBe(items()[0]))
    expect(offered()).toEqual([
      ...['Archive', 'Delete', 'Mark as junk', 'Snooze', '|'],
      ...['Favourite', 'Mark as read', 'Change category', '|'],
      'Clear selection',
    ])
    expect(outlined()).toEqual(ticked)
  })
  it('archives all of them, and Undo selects them again', async () => {
    const { api, mail, ids, ticked } = await three()
    const apply = vi.spyOn(api, 'apply')
    await choose('Archive')
    expect(apply.mock.calls).toEqual([[ticked, { type: 'archive' }]])
    expect(mail.threads.map((t) => t.id)).toEqual(ids.filter((id) => !ticked.includes(id)))
    expect(mail.checked.size).toBe(0)
    await vi.waitFor(() => expect(active()).toBe(button(ids[3]!)))
    await press('z')
    expect(mail.threads.map((t) => t.id)).toEqual(ids)
    expect([...mail.checked]).toEqual(ticked)
  })
  it('lets the selection go', async () => {
    const { mail } = await three()
    await choose('Clear selection')
    expect(mail.checked.size).toBe(0)
    await placed()
  })
  it('acts on all it was opened for, whatever happens meanwhile', async () => {
    const { api, mail, ticked } = await three()
    await moveElsewhere(api, ticked[0]!)
    mail.checked = new Set()
    await settle()
    expect(menu().getAttribute('aria-label')).toBe('3 conversations')
    expect(outlined()).toEqual(ticked.slice(1))
    const apply = vi.spyOn(api, 'apply')
    await choose('Delete')
    expect(apply.mock.calls).toEqual([[ticked, { type: 'delete' }]])
    await placed()
  })

  it('gives the focus to the place of the first one when its own row has left', async () => {
    const { api, ids, ticked } = await three()
    await moveElsewhere(api, ticked[1]!)
    expect(menus()).toHaveLength(1)
    await key('Escape')
    await vi.waitFor(() => expect(active()).toBe(button(ids[1]!)))
  })

  it.each(forms)('leads to a form for the same mail (%s)', async (name, form, pick, type) => {
    const { api, ticked } = await three()
    const { left, top } = menu().style
    await choose(name)
    // One menu gives way to the other, at the same point.
    expect(menus()).toHaveLength(1)
    expect(menu().getAttribute('aria-label')).toBe(form)
    const panel = region(form) as HTMLElement
    expect([panel.style.left, panel.style.top]).toEqual([left, top])
    await vi.waitFor(() => expect(panel.contains(active())).toBe(true))
    expect(outlined()).toEqual(ticked)
    const apply = vi.spyOn(api, 'apply')
    await pick()
    expect(apply.mock.calls.map(([ids, a]) => [ids, a.type])).toEqual([[ticked, type]])
    expect(menus()).toHaveLength(0)
    expect(outlined()).toEqual([])
    await placed()
  })
  describe.each(['before', 'after'] as const)(
    'when some of it leaves %s the form opens',
    (when) => {
      it.each(forms)('still acts on all (%s)', async (name, form, pick, type) => {
        const { api, mail, ticked } = await three()
        const change = async () => {
          await moveElsewhere(api, ticked[0]!)
          mail.checked = new Set()
          await settle()
        }
        if (when === 'before') await change()
        await choose(name)
        if (when === 'after') await change()
        expect(region(form).contains(active())).toBe(true)
        expect(outlined()).toEqual(ticked.slice(1))
        const apply = vi.spyOn(api, 'apply')
        await pick()
        expect(apply.mock.calls.map(([ids, a]) => [ids, a.type])).toEqual([[ticked, type]])
        await placed()
      })
    },
  )
  it.each(forms)('closes the form when all of it has left (%s)', async (name) => {
    const { api, ticked } = await three()
    await choose(name)
    for (const id of ticked) await moveElsewhere(api, id)
    expect(menus()).toHaveLength(0)
    expect(outlined()).toEqual([])
    await placed()
  })
  it.each(forms)('goes back to the row with Escape (%s)', async (name, form) => {
    const { api, mail, ids, ticked } = await three()
    const apply = vi.spyOn(api, 'apply')
    await choose(name)
    await vi.waitFor(() => expect(region(form).contains(active())).toBe(true))
    await key('Escape')
    expect(menus()).toHaveLength(0)
    expect(outlined()).toEqual([])
    await vi.waitFor(() => expect(active()).toBe(button(ids[2]!)))
    expect([...mail.checked]).toEqual(ticked)
    expect(apply).not.toHaveBeenCalled()
  })
  it.each([
    ['leaves the list', ''],
    // A search lists snoozed mail beside the rest.
    ['stays in the list', 'e'],
  ])('snoozes until a time of your own (the mail %s)', async (_what, search) => {
    const { api, mail } = await select()
    if (search) mail.filter({ search })
    await settle()
    const shown = mail.threads.map((t) => t.id)
    const [id, next] = shown.slice(1, 3) as [number, number]
    await rightClick(button(id))
    await choose('Snooze')
    const form = region('Snooze until')
    const field = control('Choose a date and time', form)
    ;(field.element as HTMLElement).focus()
    const value = localInput(Date.now() + 2 * DAY)
    await field.setValue(value)
    const apply = vi.spyOn(api, 'apply')
    const submit = control('Snooze', form).element as HTMLElement
    submit.focus()
    submit.click()
    await settle()
    const until = new Date(value).getTime()
    expect(apply.mock.calls).toEqual([[[id], { type: 'snooze', until }]])
    expect(menus()).toHaveLength(0)
    await placed()
    await vi.waitFor(() => expect(active()).toBe(button(search ? id : next)))
  })

  const chosen = () => [
    ...region('Category').querySelectorAll('[role=menuitemradio][aria-checked=true]'),
  ]
  it('knows the category of one conversation, not of the open one', async () => {
    const { api, mail, ids } = await select()
    const [open, other] = [mail.threads[0]!, mail.threads[1]!]
    expect(open.categoryId).not.toBe(other.categoryId)
    await mail.open(open.id)
    await settle()
    await rightClick(button(other.id))
    await choose('Change category')
    expect(chosen().map(label)).toEqual([mail.categoryById.get(other.categoryId!)!.name])
    const apply = vi.spyOn(api, 'apply')
    await pickCategory()
    expect(apply.mock.calls).toEqual([
      [[other.id], { type: 'categorize', categoryId: 'travel', learn: false }],
    ])
    await vi.waitFor(() => expect(active()).toBe(button(ids[1]!)))
    await placed()
  })
  it('checks no category for several, though they share one', async () => {
    const { mail } = await select()
    const same = mail.threads.filter((t) => t.categoryId === 'clients').map((t) => t.id)
    expect(same.length).toBeGreaterThan(1)
    same.forEach(mail.toggle)
    await settle()
    await rightClick(button(same[0]!))
    await choose('Change category')
    expect(chosen()).toEqual([])
    expect(region('Category').textContent).toContain('these senders')
  })

  describe('an answer', () => {
    const compose = () => useCompose()
    /** The first conversation is open, and the menu is open on an unread one. */
    async function beside() {
      const all = await select()
      const [open, id] = all.ids as [number, number]
      expect(all.mail.threads[1]!.unread).toBe(true)
      await all.mail.open(open)
      await settle()
      const source = (await all.api.thread(id)).messages.at(-1)!.id
      await rightClick(button(id))
      return { ...all, open, id, source }
    }

    it.each([
      ['Reply', 'reply'],
      ['Reply all', 'replyAll'],
      ['Forward', 'forward'],
    ])('opens and reads the conversation first (%s)', async (name, kind) => {
      const { api, mail, id, source } = await beside()
      const apply = api.apply
      const calls: unknown[] = []
      api.apply = async (ids, action) => {
        calls.push([ids, action.type, compose().draft])
        return apply(ids, action)
      }
      await choose(name)
      await vi.waitFor(() => expect(compose().docked).toBe(true))
      expect(mail.openId).toBe(id)
      expect(calls).toEqual([[[id], 'markRead', null]])
      expect(compose().draft).toMatchObject({ kind, sourceMessageId: source })
      expect(region('Reading pane').querySelector('h1')!.textContent!.trim()).toBe(
        mail.threads.find((t) => t.id === id)!.subject,
      )
      await placed()
    })
    it('is not started when the conversation cannot be opened', async () => {
      const { api, id } = await beside()
      const thread = api.thread
      api.thread = async (which) => {
        if (which !== id) return thread(which)
        throw { code: 'internal', message: 'It is out of reach.', retryable: true }
      }
      await choose('Reply')
      await vi.waitFor(() =>
        expect(region('Reading pane').textContent).toContain('It is out of reach.'),
      )
      await placed()
      expect(compose().draft).toBeNull()
    })
    it('is not started for another one that is opened meanwhile', async () => {
      const { api, mail, ids, id } = await beside()
      const thread = api.thread
      const held: (() => void)[] = []
      api.thread = async (which) => {
        if (which === id) await new Promise<void>((done) => held.push(done))
        return thread(which)
      }
      await choose('Reply')
      expect(held.length).toBeGreaterThan(0)
      await mail.open(ids[3]!)
      await settle()
      expect(mail.detail!.summary.id).toBe(ids[3])
      held.forEach((done) => done())
      await settle()
      await placed()
      expect(mail.openId).toBe(ids[3])
      expect(compose().draft).toBeNull()
    })
    it('is offered beside a selection, for the row alone', async () => {
      const { mail, ids, ticked } = await select(3, 4)
      await rightClick(button(ids[1]!))
      expect(offered().slice(0, 4)).toEqual(['Reply', 'Reply all', 'Forward', '|'])
      await choose('Reply')
      await vi.waitFor(() => expect(compose().docked).toBe(true))
      expect(mail.openId).toBe(ids[1])
      expect([...mail.checked]).toEqual(ticked)
    })
    it('is left out in one column while selecting, as the message is off screen', async () => {
      vi.stubGlobal('innerWidth', 640)
      const { mail, ids } = await select(3)
      await rightClick(button(ids[1]!))
      expect(offered()[0]).toBe('Archive')
      await key('Escape')
      await rightClick(button(ids[3]!))
      expect(offered()[0]).toBe('Archive')
      await key('Escape')
      mail.checked = new Set()
      await settle()
      await rightClick(button(ids[1]!))
      expect(offered().slice(0, 4)).toEqual(['Reply', 'Reply all', 'Forward', '|'])
      await choose('Reply')
      await vi.waitFor(() => expect(compose().docked).toBe(true))
      expect(mail.openId).toBe(ids[1])
      await placed()
    })
  })
})
