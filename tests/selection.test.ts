import { afterEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'
import { localInput } from '@/lib/snooze'
import { useActions } from '@/stores/actions'
import { useAi } from '@/stores/ai'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import { useSettings } from '@/stores/settings'
import { useUi } from '@/stores/ui'
import { click, control, elsewhere, press, region, settle, start, text } from './helpers'

const DAY = 86_400_000

afterEach(() => void vi.unstubAllGlobals())

/** Starts in the inbox with that many of its first conversations selected. */
async function select(count: number, from = 0) {
  const { api } = await start()
  const mail = useMail()
  const ids = mail.threads.slice(from, from + count).map((t) => t.id)
  ids.forEach(mail.toggle)
  await settle()
  return { api, mail, ids }
}
const bar = () => region('Actions for selected conversations')

describe('a selection', () => {
  it('stays while its mail stays in the list', async () => {
    const { api, mail, ids } = await select(3)
    await press('s')
    expect([...mail.checked]).toEqual(ids)
    await press('u')
    expect([...mail.checked]).toEqual(ids)
    await press('l')
    await click('Travel', region('Category'))
    expect(mail.threads.filter((t) => t.categoryId === 'travel').map((t) => t.id)).toEqual(
      expect.arrayContaining(ids),
    )
    expect([...mail.checked]).toEqual(ids)
    const apply = vi.spyOn(api, 'apply')
    await press('e')
    expect(apply).toHaveBeenCalledWith(ids, { type: 'archive' })
    expect(mail.checked.size).toBe(0)
  })
  it('loses what an action took out of the list, and nothing else', async () => {
    const { mail, ids } = await select(3)
    await mail.apply({ type: 'archive' }, { ids: [ids[0]!] })
    expect([...mail.checked]).toEqual(ids.slice(1))
  })
  it('is left alone by an action on another conversation', async () => {
    const { mail, ids } = await select(2)
    const other = mail.threads[4]!.id
    await mail.apply({ type: 'archive' }, { ids: [other] })
    expect(mail.threads.some((t) => t.id === other)).toBe(false)
    expect([...mail.checked]).toEqual(ids)
  })
  it('loses mail that a filter no longer shows', async () => {
    const { mail, ids } = await select(1)
    mail.filter({ unread: true })
    await settle()
    const unread = mail.threads.find((t) => !ids.includes(t.id))!.id
    mail.toggle(unread)
    await settle()
    await mail.apply({ type: 'markRead' })
    expect(mail.threads.some((t) => t.id === unread)).toBe(false)
    expect(mail.checked.size).toBe(0)
  })
})

describe('the header of the list', () => {
  const all = () => control('Select all shown').attributes('aria-checked')
  const said = () => region('Conversations').querySelector('[role=status]')!.textContent
  const search = () => document.querySelector('[aria-label="Search mail"]')

  it('makes room for the count, and comes back', async () => {
    const { mail } = await select(3)
    const list = region('Conversations')
    expect(search()).toBeNull()
    expect(list.querySelector('h1')).toBeNull()
    expect(list.textContent).toContain('3 selected')
    await click('Clear', list)
    expect(mail.checked.size).toBe(0)
    expect(search()).not.toBeNull()
    expect(list.querySelector('h1')!.textContent).toBe('Inbox')
    mail.toggle(mail.threads[0]!.id)
    await settle()
    expect(search()).toBeNull()
    await press('Escape')
    expect(search()).not.toBeNull()
  })
  it('selects all that is shown, or nothing', async () => {
    const { mail } = await select(2)
    expect(all()).toBe('mixed')
    await click('Select all shown')
    expect(mail.checked.size).toBe(mail.threads.length)
    expect(all()).toBe('true')
    mail.toggle(mail.threads[0]!.id)
    await settle()
    expect(all()).toBe('mixed')
    await click('Select all shown')
    await click('Select all shown')
    expect(mail.checked.size).toBe(0)
  })
  it('goes by the rows, not by how many are selected', async () => {
    const { mail } = await select(0)
    const open = mail.threads[0]!
    const other = mail.threads.find((t) => t.id !== open.id)!
    await mail.open(open.id)
    mail.filter({ search: other.subject })
    await settle()
    expect(mail.threads.map((t) => t.id)).toEqual([other.id])
    await press('x')
    expect(all()).toBe('mixed')
    await click('Select all shown')
    expect(new Set(mail.checked)).toEqual(new Set([open.id, other.id]))
    expect(all()).toBe('true')
    await click('Select all shown')
    expect(mail.checked.size).toBe(0)
  })
  it('says how many are selected, in a region that was there before', async () => {
    const { mail } = await select(0)
    const status = region('Conversations').querySelector('[role=status]')
    expect(said()).toBe('')
    mail.toggle(mail.threads[0]!.id)
    await settle()
    expect(region('Conversations').querySelector('[role=status]')).toBe(status)
    expect(said()).toBe('1 selected')
    mail.toggle(mail.threads[1]!.id)
    await settle()
    expect(said()).toBe('2 selected')
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    mail.checked = new Set()
    await nextTick()
    expect(said()).toBe('Selection cleared')
    vi.advanceTimersByTime(5000)
    await nextTick()
    expect(said()).toBe('')
    vi.useRealTimers()
  })
  it.each([1280, 640])('gives way to a search (window: %spx)', async (width) => {
    vi.stubGlobal('innerWidth', width)
    const { mail } = await select(2)
    await mail.open(mail.threads[0]!.id)
    await settle()
    await press('k', { ctrlKey: true, metaKey: true })
    expect(mail.checked.size).toBe(2)
    useUi().palette = false
    await settle()
    await press('/')
    expect(mail.checked.size).toBe(0)
    expect(document.activeElement).toBe(search())
    const list = region('Conversations') as HTMLElement
    expect(list.style.display).not.toBe('none')
  })
})

describe('the actions for a selection', () => {
  const names = (scope: Element) =>
    [...scope.querySelectorAll('button')].map((b) => b.getAttribute('aria-label'))
  const focus = () => document.activeElement!.getAttribute('aria-label')
  const key = async (name: string) => {
    document.activeElement!.dispatchEvent(
      new KeyboardEvent('keydown', { key: name, bubbles: true, cancelable: true }),
    )
    await settle()
  }
  const refused = { code: 'internal', message: 'The list is out of reach.', retryable: true }

  it.each([
    ['inbox', ['Archive', 'Delete', 'Mark as junk', 'Snooze']],
    // Only mail in the inbox can be snoozed.
    ['archive', ['Move to Inbox', 'Delete', 'Mark as junk']],
    ['trash', ['Move to Inbox', 'Delete for good']],
    ['junk', ['Move to Inbox', 'Delete for good']],
  ] as const)('are in the list and nowhere else (%s)', async (place, first) => {
    const { mail } = await select(0)
    const some = mail.threads.slice(0, 3).map((t) => t.id)
    const [archive, trash, junk] = [
      { type: 'archive' },
      { type: 'delete' },
      { type: 'junk' },
    ] as const
    if (place !== 'inbox') await mail.apply({ archive, trash, junk }[place], { ids: some })
    mail.go(place)
    await settle()
    const [a, b] = mail.threads.map((t) => t.id)
    await mail.open(a!)
    mail.toggle(b!)
    await settle()
    expect(region('Conversations').contains(bar())).toBe(true)
    const here = names(bar())
    expect(here).toEqual([
      ...first,
      expect.stringMatching(/Favourite/),
      expect.stringMatching(/^Mark as (un)?read$/),
      'Change category',
    ])
    for (const name of here) expect(names(region('Reading pane'))).not.toContain(name)
  })
  it('are one Tab stop, with arrows inside it', async () => {
    const { mail } = await select(2)
    const stops = () => [...bar().querySelectorAll('button')].filter((b) => b.tabIndex === 0)
    expect(stops()).toHaveLength(1)
    stops()[0]!.focus()
    expect(focus()).toBe('Archive')
    await key('ArrowLeft')
    expect(focus()).toBe('Change category')
    await key('ArrowRight')
    await key('ArrowRight')
    expect(focus()).toBe('Delete')
    await key('End')
    expect(focus()).toBe('Change category')
    await key('Home')
    expect(focus()).toBe('Archive')
    await key('ArrowRight')
    await key('ArrowRight')
    expect(stops()).toEqual([document.activeElement])
    // Trash has no such button, so the stop falls back to one that is there.
    await mail.apply({ type: 'delete' })
    mail.go('trash')
    await settle()
    mail.toggle(mail.threads[0]!.id)
    await settle()
    expect(stops()).toHaveLength(1)
  })
  it.each([
    ['h', 'Snooze until'],
    ['l', 'Category'],
  ])('open one menu with %s, though a message is open', async (name, label) => {
    const { mail } = await select(2, 1)
    await mail.open(mail.threads[0]!.id)
    await settle()
    await press(name)
    expect(document.querySelectorAll('[role=menu]')).toHaveLength(1)
    expect(region(label).contains(document.activeElement)).toBe(true)
    const button = control(name === 'h' ? 'Snooze' : 'Change category', bar())
    expect(button.attributes('aria-expanded')).toBe('true')
  })
  it('wait while the list cannot be shown', async () => {
    const { api, mail, ids } = await select(2)
    const threads = api.threads
    api.threads = () => Promise.reject(refused)
    ;(control('Archive', bar()).element as HTMLElement).focus()
    await mail.refresh()
    await settle()
    expect(region('Conversations').textContent).toContain('2 selected')
    expect(names(bar()).length).toBeGreaterThan(0)
    expect([...bar().querySelectorAll('button')].every((b) => b.disabled)).toBe(true)
    expect(control('Select all shown').attributes('disabled')).toBeDefined()
    expect(document.activeElement!.textContent!.trim()).toBe('Clear')
    const apply = vi.spyOn(api, 'apply')
    for (const name of ['e', 's', 'u', 'h', 'l']) await press(name)
    expect(apply).not.toHaveBeenCalled()
    expect(document.querySelector('[role=menu]')).toBeNull()

    // Still so while it loads again. Then what has left the list is let go.
    // An app of an earlier test can ask too, so every request is let go.
    const waiting: (() => void)[] = []
    api.threads = async (q) => {
      await new Promise<void>((done) => waiting.push(done))
      const page = await threads(q)
      return { ...page, items: page.items.filter((t) => t.id !== ids[0]) }
    }
    await click('Try again', region('Conversations'))
    expect(region('Conversations').textContent).toContain('2 selected')
    expect([...bar().querySelectorAll('button')].every((b) => b.disabled)).toBe(true)
    waiting.forEach((done) => done())
    await settle()
    expect([...mail.checked]).toEqual([ids[1]])
    expect([...bar().querySelectorAll('button')].some((b) => b.disabled)).toBe(false)
  })
  it('close their menu when the list cannot be shown', async () => {
    const { api, mail } = await select(2)
    await press('h')
    expect(document.querySelector('[role=menu]')).not.toBeNull()
    api.threads = () => Promise.reject(refused)
    await mail.refresh()
    await settle()
    expect(document.querySelector('[role=menu]')).toBeNull()
    expect(document.activeElement!.textContent!.trim()).toBe('Clear')
  })
  it('work on the open conversation when a search finds nothing', async () => {
    const { api, mail } = await select(0)
    const open = mail.threads[0]!.id
    await mail.open(open)
    mail.filter({ search: 'nothing-has-this-word' })
    await settle()
    await press('x')
    expect(control('Select all shown').attributes('aria-checked')).toBe('mixed')
    const apply = vi.spyOn(api, 'apply')
    await press('e')
    expect(apply.mock.calls).toEqual([[[open], { type: 'archive' }]])
  })
  it('keep all that is still there after trying again, however far down', async () => {
    const { api } = await start()
    const mail = useMail()
    const some = mail.threads[0]!
    const rows = Array.from({ length: 200 }, (_, i) => ({ ...some, id: 1000 + i }))
    const threads: typeof api.threads = async (q) => {
      const from = Number(q.cursor ?? 0)
      const next = from + q.limit
      return { items: rows.slice(from, next), nextCursor: next < 200 ? `${next}` : null }
    }
    api.threads = threads
    mail.go('inbox')
    await settle()
    while (mail.threads.length < 180) await mail.loadMore()
    ;[1005, 1175].forEach(mail.toggle)
    api.threads = () => Promise.reject(refused)
    await mail.refresh()
    await settle()
    await click('Try again', region('Conversations'))
    expect(control('Select all shown').attributes('aria-checked')).toBe('mixed')
    api.threads = threads
    await click('Try again', region('Conversations'))
    expect([...mail.checked]).toEqual([1005, 1175])
    expect(region('Conversations').textContent).not.toContain('Try again')
  })
  it('can still be let go when the list cannot be shown', async () => {
    const { api, mail } = await select(2)
    api.threads = () => Promise.reject(refused)
    await mail.refresh()
    await settle()
    await click('Clear')
    expect(mail.checked.size).toBe(0)
  })
})

describe('a selection in the Unread list', () => {
  /** Shows the unread mail, which leaves the list once it has been read. */
  async function unread() {
    const { api } = await start()
    const mail = useMail()
    mail.filter({ unread: true })
    await settle()
    return { api, mail, ids: mail.threads.map((t) => t.id) }
  }
  it('stays while its conversations are opened one after another', async () => {
    const { api, mail, ids } = await unread()
    const [a, b, c] = ids as [number, number, number]
    ;[a, b, c].forEach(mail.toggle)
    for (const id of [a, b, c]) {
      await mail.open(id)
      await settle()
    }
    expect([...mail.checked]).toEqual([a, b, c])
    expect(mail.threads.map((t) => t.id)).toEqual(ids)
    const apply = vi.spyOn(api, 'apply')
    await press('e')
    expect(apply.mock.calls).toEqual([[[a, b, c], { type: 'archive' }]])
    expect(mail.threads.map((t) => t.id)).toEqual(ids.slice(3))
  })
  it('keeps one that was read before it was selected', async () => {
    const { mail, ids } = await unread()
    await mail.open(ids[0]!)
    await press('x')
    await mail.open(ids[1]!)
    await settle()
    expect(mail.targets).toEqual([ids[0]])
    // Once let go, it leaves like any other mail that has been read.
    mail.checked = new Set()
    await mail.refresh()
    expect(mail.threads.some((t) => t.id === ids[0])).toBe(false)
  })
  it('lets go of what is marked as read on purpose', async () => {
    const { mail, ids } = await unread()
    await mail.open(ids[0]!)
    ids.slice(0, 2).forEach(mail.toggle)
    await mail.open(ids[2]!)
    await settle()
    expect([...mail.checked]).toEqual(ids.slice(0, 2))
    await mail.apply({ type: 'markRead' })
    expect(mail.checked.size).toBe(0)
  })
})

describe('the command palette', () => {
  it('closes when what it was opened for has left, and acts on nothing else', async () => {
    const { api, mail, ids } = await select(1, 1)
    await mail.open(mail.threads[0]!.id)
    await settle()
    await press('k', { ctrlKey: true, metaKey: true })
    await elsewhere(api, ids, { type: 'archive' })
    await vi.waitFor(() => expect(mail.checked.size).toBe(0))
    await settle()
    expect(useUi().palette).toBe(false)
  })
})

describe('undo of an action on a selection', () => {
  it('selects the mail again that comes back', async () => {
    const { mail, ids } = await select(3)
    await press('e')
    expect(mail.checked.size).toBe(0)
    await press('z')
    expect(mail.threads.map((t) => t.id)).toEqual(expect.arrayContaining(ids))
    expect([...mail.checked]).toEqual(ids)
  })
  it('selects nothing in another list, though the mail is in it', async () => {
    const { mail, ids } = await select(2)
    await mail.apply({ type: 'markUnread' })
    await press('e')
    mail.filter({ unread: true })
    await settle()
    await press('z')
    expect(mail.threads.map((t) => t.id)).toEqual(expect.arrayContaining(ids))
    expect(mail.checked.size).toBe(0)
  })
  it('selects all of it again, however far the list was loaded', async () => {
    const { api } = await start()
    const mail = useMail()
    const some = mail.threads[0]!
    const inbox = new Set(Array.from({ length: 200 }, (_, i) => 1000 + i))
    api.threads = async (q) => {
      const all = [...inbox].sort((a, b) => a - b).map((id) => ({ ...some, id }))
      const from = Number(q.cursor ?? 0)
      const next = from + q.limit
      return { items: all.slice(from, next), nextCursor: next < all.length ? `${next}` : null }
    }
    api.apply = async (ids) => {
      ids.forEach((id) => inbox.delete(id))
      return { undoToken: 'undo', changed: ids }
    }
    api.listed = async (_list, ids) => ids.filter((id) => inbox.has(id))
    api.undo = async () => Array.from({ length: 200 }, (_, i) => inbox.add(1000 + i)) && undefined
    mail.go('inbox')
    await settle()
    while (mail.threads.length < 180) await mail.loadMore()
    mail.toggleAll()
    const ticked = mail.checked.size
    expect(ticked).toBeGreaterThanOrEqual(180)
    await press('e')
    expect(mail.threads.length).toBeLessThan(60)
    await press('z')
    expect(mail.checked.size).toBe(ticked)
  })
  it('adds to what is left of the same selection', async () => {
    const { api } = await start()
    const mail = useMail()
    const ids = mail.threads.slice(0, 2).map((t) => t.id)
    await api.apply(ids, { type: 'markUnread' })
    mail.filter({ unread: true })
    await settle()
    await mail.open(ids[0]!)
    ids.forEach(mail.toggle)
    // The open one keeps its place in the unread list, and so its tick.
    await mail.apply({ type: 'markRead' })
    expect([...mail.checked]).toEqual([ids[0]])
    await press('z')
    expect(new Set(mail.checked)).toEqual(new Set(ids))
  })
  it('works before the list has caught up with the action', async () => {
    const { api } = await start()
    const mail = useMail()
    const sorted = mail.threads.filter((t) => t.categoryId === mail.threads[0]!.categoryId)
    mail.filter({ category: sorted[0]!.categoryId })
    await settle()
    const ids = mail.threads.slice(0, 2).map((t) => t.id)
    ids.forEach(mail.toggle)
    const held: (() => void)[] = []
    const wait = () => new Promise<void>((done) => held.push(done))
    const release = async () => {
      held.splice(0).forEach((done) => done())
      await settle()
    }
    const [threads, undo] = [api.threads, api.undo]
    api.threads = async (q) => {
      const page = await threads(q)
      await wait()
      return page
    }
    void mail.apply({ type: 'categorize', categoryId: null, learn: false })
    await settle()
    // Undo is on offer, and the list still shows both.
    expect(mail.checked.size).toBe(2)
    api.undo = async (token) => {
      await wait()
      await undo(token)
    }
    const lists = held.splice(0)
    await press('z')
    lists.forEach((done) => done())
    await settle()
    expect(mail.checked.size).toBe(0)
    api.threads = threads
    await release()
    expect(new Set(mail.checked)).toEqual(new Set(ids))
  })
})

describe('an action that takes the open conversation with the selection', () => {
  it.each([false, true])(
    'opens and reads nothing else (refresh meanwhile: %s)',
    async (meanwhile) => {
      const { api, mail, ids } = await select(2)
      await mail.open(ids[0]!)
      await settle()
      const unread = mail.threads.filter((t) => t.unread && !ids.includes(t.id)).map((t) => t.id)
      expect(unread.length).toBeGreaterThan(0)
      const apply = api.apply
      const calls = vi.fn()
      api.apply = async (which, action) => {
        calls(which, action.type)
        const result = await apply(which, action)
        if (meanwhile) await mail.refresh()
        return result
      }
      await press('e')
      expect(mail.openId).toBeNull()
      expect(calls.mock.calls).toEqual([[ids, 'archive']])
      expect(mail.threads.filter((t) => t.unread).map((t) => t.id)).toEqual(unread)
    },
  )
})

describe('an action on the open conversation', () => {
  it('opens nothing else while others are selected', async () => {
    const { api, mail, ids } = await select(2, 1)
    const open = mail.threads[0]!.id
    await mail.open(open)
    const apply = vi.spyOn(api, 'apply')
    await mail.apply({ type: 'archive' }, { ids: [open] })
    await settle()
    expect(mail.openId).toBeNull()
    expect(apply.mock.calls).toEqual([[[open], { type: 'archive' }]])
    expect([...mail.checked]).toEqual(ids)
  })
  it.each([
    ['folder', (mail: ReturnType<typeof useMail>) => mail.go('sent')],
    ['search', (mail: ReturnType<typeof useMail>) => mail.filter({ search: 'zzzz' })],
  ])('opens nothing from the old list after a change of %s', async (_what, change) => {
    const { api } = await start()
    const mail = useMail()
    await press('j')
    const apply = api.apply
    let finish = () => {}
    api.apply = async (...args) => {
      await new Promise<void>((done) => (finish = done))
      return apply(...args)
    }
    await press('e')
    change(mail)
    await settle()
    const now = mail.threads.map((t) => t.id)
    finish()
    await settle()
    expect(mail.threads.map((t) => t.id)).toEqual(now)
    expect(mail.openId).toBeNull()
  })
})

describe('a menu', () => {
  const menus = [
    ['h', () => click(/^Tomorrow morning/), 'snooze'],
    ['l', () => click('Travel', region('Category')), 'categorize'],
  ] as const
  const shown = () => document.querySelector('[role=menu]')

  it.each(menus)('acts on all it was opened for (%s)', async (key, pick, type) => {
    const { api, mail, ids } = await select(2, 1)
    await press(key)
    // One of them is moved on another device while the menu is open.
    await elsewhere(api, [ids[0]!], { type: 'archive' })
    await vi.waitFor(() => expect([...mail.checked]).toEqual([ids[1]]))
    await settle()
    const apply = vi.spyOn(api, 'apply')
    await pick()
    expect(apply.mock.calls.map(([which, a]) => [which, a.type])).toEqual([[ids, type]])
  })
  it.each(['toolbar', 'bar'])("snoozes until a time of one's own (from the %s)", async (where) => {
    const { api, mail, ids } = await select(where === 'bar' ? 2 : 0)
    const open = mail.threads[0]!.id
    if (where === 'toolbar') await mail.open(open)
    await settle()
    await press('h')
    const until = new Date(Date.now() + 2 * DAY).setSeconds(0, 0)
    await control('Choose a date and time').setValue(localInput(until))
    const apply = vi.spyOn(api, 'apply')
    region('Snooze until').querySelector('form')!.dispatchEvent(new Event('submit'))
    await settle()
    const wanted = where === 'bar' ? ids : [open]
    // With one open, the next one is opened and read.
    expect(apply.mock.calls[0]).toEqual([wanted, { type: 'snooze', until }])
    expect(shown()).toBeNull()
  })
  it.each([
    ['h', true],
    ['h', false],
    ['l', true],
    ['l', false],
  ])('closes when all of that has left (%s, a message open: %s)', async (key, open) => {
    const { api, mail, ids } = await select(1, 1)
    if (open) await mail.open(mail.threads[0]!.id)
    await settle()
    await press(key)
    expect(shown()!.contains(document.activeElement)).toBe(true)
    await elsewhere(api, ids, { type: 'archive' })
    await vi.waitFor(() => expect(mail.checked.size).toBe(0))
    await settle()
    expect(shown()).toBeNull()
    expect(document.activeElement).not.toBe(document.body)
    if (!open) await mail.open(mail.threads[0]!.id)
    await settle()
    expect(shown()).toBeNull()
  })
  it('stays when only snoozed mail is left, and does not come back by itself', async () => {
    const { api } = await start()
    const mail = useMail()
    const [a, b, c] = mail.threads.slice(0, 3).map((t) => t.id) as [number, number, number]
    await api.apply([a], { type: 'snooze', until: Date.now() + DAY })
    mail.filter({ search: 'e' })
    await settle()
    await mail.open(c)
    ;[a, b].forEach(mail.toggle)
    await settle()
    await press('h')
    await elsewhere(api, [b], { type: 'delete' })
    await vi.waitFor(() => expect([...mail.checked]).toEqual([a]))
    await settle()
    expect(shown()).not.toBeNull()
    mail.checked = new Set()
    await settle()
    expect(shown()).toBeNull()
  })
  it('knows the category before the conversation has loaded', async () => {
    const { api } = await start()
    const mail = useMail()
    const sorted = mail.threads.find((t) => t.categoryId)!
    api.thread = () => new Promise(() => {})
    void mail.open(sorted.id)
    await settle()
    await press('l')
    const chosen = region('Category').querySelector('[aria-checked=true]')!
    expect(chosen.textContent).toContain(mail.categoryById.get(sorted.categoryId!)!.name)
  })
})

describe('the message, while others are selected', () => {
  const pane = () => region('Reading pane')
  it('stays open, and a click on a row shows that one', async () => {
    const { api, mail, ids } = await select(0)
    const [open, ticked] = mail.threads
    await mail.open(open!.id)
    mail.toggle(ticked!.id)
    await settle()
    expect(pane().querySelector('h1')!.textContent!.trim()).toBe(open!.subject)
    expect(pane().textContent).not.toContain('selected')
    const apply = vi.spyOn(api, 'apply')
    const next = mail.threads.find((t) => t.unread && t.id !== ticked!.id)!
    await click(new RegExp(next.subject), region('Conversations').querySelector('ul')!)
    expect(pane().querySelector('h1')!.textContent!.trim()).toBe(next.subject)
    expect(apply.mock.calls).toEqual([[[next.id], { type: 'markRead' }]])
    expect([...mail.checked]).toEqual([...ids, ticked!.id])
  })
  it('gives way to the empty page when none is open', async () => {
    await select(2)
    expect(pane().textContent).toContain('Select a conversation to read it')
    expect(pane().querySelector('[role=toolbar]')).toBeNull()
  })
  it('is answered with R, while E acts on the selection', async () => {
    const { api, mail, ids } = await select(2, 1)
    const open = mail.threads[0]!.id
    await mail.open(open)
    await press('r')
    expect(useCompose().docked).toBe(true)
    document.querySelector<HTMLElement>('[data-row] > button')!.focus()
    const apply = vi.spyOn(api, 'apply')
    await press('e')
    expect(apply.mock.calls).toEqual([[ids, { type: 'archive' }]])
    expect(mail.openId).toBe(open)
    expect(useCompose().docked).toBe(true)
    expect(pane().contains(document.querySelector('section[aria-label=Reply]'))).toBe(true)
  })
  it('keeps the controls that are only for one conversation', async () => {
    const { mail } = await select(2, 1)
    await mail.open(mail.threads[0]!.id)
    await settle()
    const tools = region('Conversation actions')
    for (const name of ['Reply', 'Reply all', 'Forward', 'Ask AI', 'Next conversation'])
      expect(() => control(name, tools)).not.toThrow()
    await press('i')
    expect(pane().querySelector('section[aria-label="Ask AI"]')).not.toBeNull()
  })
  it('is the only one that an AI suggestion sorts', async () => {
    const { api } = await start()
    await api.setAiKey('anthropic', 'sk-ant-synthetic')
    const { settings } = (await api.aiProviders()).find((p) => p.hasKey)!
    await api.saveAiSettings({ ...settings, conditionsConfirmed: true })
    await useAi().load()
    const mail = useMail()
    const [open, ...others] = mail.threads.slice(0, 4).map((t) => t.id)
    await mail.open(open!)
    await press('i')
    await click('Suggest a category')
    await click('Send and suggest a category')
    const accept = control('Move to Clients')
    const apply = vi.spyOn(api, 'apply')
    others.forEach(mail.toggle)
    await accept.trigger('click')
    await settle()
    expect(apply.mock.calls).toEqual([
      [[open], { type: 'categorize', categoryId: 'clients', learn: false }],
    ])
    expect([...mail.checked]).toEqual(others)
  })
  it.each(['sorted', 'unsorted'])('has its own category menu (%s)', async (what) => {
    const { api } = await start()
    const mail = useMail()
    const open = mail.threads.find((t) => !!t.categoryId === (what === 'sorted'))!
    const name = open.categoryId
      ? mail.categoryById.get(open.categoryId)!.name
      : 'Choose a category'
    await mail.open(open.id)
    await settle()
    mail.toggle(mail.threads.find((t) => t.id !== open.id)!.id)
    await settle()
    const button = control(name, region('Reading pane'))
    const apply = vi.spyOn(api, 'apply')
    await button.trigger('click')
    expect(button.attributes('aria-expanded')).toBe('true')
    await click('Travel', region('Category'))
    expect(apply.mock.calls.map(([ids, a]) => [ids, a.type])).toEqual([[[open.id], 'categorize']])
  })
  it('keeps the focus on the category that was changed', async () => {
    await start()
    const mail = useMail()
    await mail.open(mail.threads.find((t) => !t.categoryId)!.id)
    await settle()
    const button = control('Choose a category', region('Reading pane'))
    await click('Choose a category', region('Reading pane'))
    await click('Travel', region('Category'))
    expect(document.activeElement).toBe(button.element)
    expect(button.text()).toBe('Travel')
  })
  it('never has two menus open, wherever its own was clicked', async () => {
    const { mail } = await select(1, 1)
    const open = mail.threads.find((t) => t.categoryId && !mail.checked.has(t.id))!
    await mail.open(open.id)
    await settle()
    await click(mail.categoryById.get(open.categoryId!)!.name, pane())
    // A click beside the items gives the focus to the menu itself, not to the page.
    const menu = region('Category') as HTMLElement
    menu.focus()
    expect(document.activeElement).toBe(menu)
    menu.dispatchEvent(new KeyboardEvent('keydown', { key: 'l', bubbles: true }))
    await settle()
    expect(document.querySelectorAll('[role=menu]')).toHaveLength(1)
    menu.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }))
    expect(document.activeElement!.getAttribute('role')).toBe('menuitemradio')
  })
  it('gives the focus a place when another one opens over its category menu', async () => {
    await start()
    const mail = useMail()
    const [first, second] = mail.threads.filter((t) => t.categoryId)
    await mail.open(first!.id)
    await settle()
    await click(mail.categoryById.get(first!.categoryId!)!.name, region('Reading pane'))
    expect(region('Category').contains(document.activeElement)).toBe(true)
    await mail.open(second!.id)
    await settle()
    expect(document.querySelector('[role=menu]')).toBeNull()
    expect(document.activeElement).not.toBe(document.body)
  })
})

describe('a reply under its conversation', () => {
  const reply = () => document.querySelector<HTMLElement>('section[aria-label=Reply]')!
  const typed = () => (control('Message', reply()).element as HTMLTextAreaElement).value
  const width = async (to: number) => {
    vi.stubGlobal('innerWidth', to)
    dispatchEvent(new Event('resize'))
    await settle()
  }
  /** Answers the first conversation, then leaves the reply for the list. */
  async function answering() {
    const { api } = await start()
    const mail = useMail()
    const open = mail.threads[0]!.id
    await mail.open(open)
    await press('r')
    await control('Message').setValue('Half a sentence')
    const row = document.querySelector<HTMLElement>('[data-row] > button')!
    row.focus()
    return { api, mail, open, row, others: mail.threads.slice(1, 3).map((t) => t.id) }
  }

  it('stays there when others are selected', async () => {
    const { mail, row, others } = await answering()
    others.forEach(mail.toggle)
    await settle()
    expect(useCompose().docked).toBe(true)
    expect(document.activeElement).toBe(row)
    mail.checked = new Set()
    await settle()
    expect(region('Reading pane').contains(reply())).toBe(true)
    expect(typed()).toBe('Half a sentence')
    expect(document.activeElement).toBe(row)
  })
  it('floats when an action takes its conversation away', async () => {
    const { mail, open, others } = await answering()
    ;[open, ...others].forEach(mail.toggle)
    await press('e')
    expect(mail.openId).toBeNull()
    expect(region('Reading pane').contains(reply())).toBe(false)
    expect(typed()).toBe('Half a sentence')
    expect(reply().contains(document.activeElement)).toBe(false)
  })
  it('takes a half-typed recipient along', async () => {
    const { mail, open } = await answering()
    await control('To', reply()).setValue('ann')
    mail.toggle(open)
    await press('e')
    expect(region('Reading pane').contains(reply())).toBe(false)
    expect((control('To', reply()).element as HTMLInputElement).value).toBe('ann')
    await useCompose().close()
    await useCompose().create()
    await settle()
    expect((control('To').element as HTMLInputElement).value).toBe('')
  })
  it('waits with its message in one column, instead of covering the list', async () => {
    const { mail, others } = await answering()
    await width(640)
    others.forEach(mail.toggle)
    await settle()
    const pane = region('Reading pane') as HTMLElement
    expect(pane.style.display).toBe('none')
    expect(document.querySelectorAll('section[aria-label=Reply]')).toHaveLength(1)
    expect(pane.contains(reply())).toBe(true)
    mail.checked = new Set()
    await settle()
    expect(pane.style.display).not.toBe('none')
    expect(typed()).toBe('Half a sentence')
    expect(reply().contains(document.activeElement)).toBe(false)
  })
  it('keeps the focus when it moves while being written', async () => {
    const { mail, open, others } = await answering()
    await mail.open(others[0]!)
    await settle()
    expect(region('Reading pane').contains(reply())).toBe(false)
    ;(control('Message', reply()).element as HTMLElement).focus()
    await mail.open(open)
    await settle()
    expect(region('Reading pane').contains(reply())).toBe(true)
    expect(document.activeElement).toBe(control('Message', reply()).element)
  })
  it('takes the focus when it is opened, as before', async () => {
    const { mail, others } = await answering()
    await useCompose().close()
    await mail.open(others[0]!)
    await press('r')
    expect(document.activeElement).toBe(control('Message', reply()).element)
  })
})

describe('snoozed and other mail selected together', () => {
  async function mixed(snoozed: number) {
    const { api } = await start()
    const mail = useMail()
    const ids = mail.threads.slice(0, 2).map((t) => t.id)
    await api.apply(ids.slice(0, snoozed), { type: 'snooze', until: Date.now() + DAY })
    // A search lists snoozed mail beside the rest.
    mail.filter({ search: 'e' })
    await settle()
    ids.forEach(mail.toggle)
    await settle()
    return { api, mail, ids }
  }
  it('can be snoozed until one time', async () => {
    const { api, ids } = await mixed(1)
    expect(bar().querySelector('[aria-label="Bring back now"]')).toBeNull()
    const apply = vi.spyOn(api, 'apply')
    await press('h')
    await click(/^Tomorrow morning/)
    expect(apply.mock.calls.map(([which, a]) => [which, a.type])).toEqual([[ids, 'snooze']])
  })
  it('offers to bring back only mail that is all snoozed', async () => {
    const { mail, ids } = await mixed(2)
    await press('h')
    expect(text()).not.toContain('Tomorrow morning')
    await click('Bring back now', bar())
    const back = mail.threads.filter((t) => ids.includes(t.id))
    expect(back.map((t) => t.snoozedUntil)).toEqual([null, null])
  })
})

describe('a range', () => {
  const row = (id: number) =>
    document.querySelector<HTMLElement>(`[data-id="${id}"] [data-row] > button`)!
  const box = (id: number) =>
    document.querySelector<HTMLElement>(`[data-id="${id}"] [role=checkbox]`)!
  /** As a browser does it: the focus moves when the pointer goes down, before the click. */
  async function shiftClick(on: HTMLElement) {
    on.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, shiftKey: true }))
    on.focus()
    on.dispatchEvent(new MouseEvent('click', { bubbles: true, shiftKey: true }))
    await settle()
  }
  /** An inbox with these places selected one by one. */
  async function picked(...places: number[]) {
    const all = await select(0)
    const ids = all.mail.threads.map((t) => t.id)
    places.forEach((i) => all.mail.toggle(ids[i]!))
    await settle()
    return { ...all, ids }
  }
  const same = (ids: number[]) => expect(new Set(useMail().checked)).toEqual(new Set(ids))

  it.each([
    ['the row', row, 1280],
    ['its checkbox', box, 1280],
    ['the row in one column', row, 640],
  ])('goes from the row last selected to %s', async (_what, part, width) => {
    vi.stubGlobal('innerWidth', width)
    const { mail, ids } = await picked(1)
    const unread = mail.threads.filter((t) => t.unread).length
    await shiftClick(part(ids[5]!))
    same(ids.slice(1, 6))
    expect(mail.openId).toBeNull()
    expect(mail.threads.filter((t) => t.unread)).toHaveLength(unread)
    expect(document.activeElement).toBe(part(ids[5]!))
  })
  it('goes upwards too, and only adds', async () => {
    const { ids } = await picked(8, 5)
    await shiftClick(row(ids[2]!))
    same([ids[2], ids[3], ids[4], ids[5], ids[8]] as number[])
    // From where the last one ended.
    await shiftClick(row(ids[0]!))
    same([...ids.slice(0, 6), ids[8]!])
    await shiftClick(row(ids[3]!))
    same([...ids.slice(0, 6), ids[8]!])
  })
  it('starts at the row last let go', async () => {
    const { mail, ids } = await picked(0, 4)
    mail.toggle(ids[4]!)
    await shiftClick(row(ids[6]!))
    same([ids[0], ids[4], ids[5], ids[6]] as number[])
  })
  it('starts at a row that was let go as the only one', async () => {
    const { mail, ids } = await picked(4)
    mail.toggle(ids[4]!)
    await shiftClick(row(ids[6]!))
    same(ids.slice(4, 7))
  })
  it('starts at the open row, else at the focused one, else is one row', async () => {
    const { mail, ids } = await picked()
    row(ids[7]!).focus()
    await mail.open(ids[1]!)
    await settle()
    row(ids[7]!).focus()
    await shiftClick(row(ids[3]!))
    same(ids.slice(1, 4))
    mail.checked = new Set()
    mail.close()
    await settle()
    row(ids[7]!).focus()
    await shiftClick(row(ids[5]!))
    same(ids.slice(5, 8))
    mail.checked = new Set()
    await settle()
    ;(document.activeElement as HTMLElement).blur()
    await shiftClick(row(ids[9]!))
    same([ids[9]!])
  })
  it.each([
    [
      'has left the list',
      (ids: number[]) => useMail().apply({ type: 'archive' }, { ids: [ids[2]!] }),
    ],
    ['was let go with all others', () => (useMail().checked = new Set())],
  ])('does not start at a row that %s', async (_why, change) => {
    const { mail, ids } = await picked(0, 2)
    await change(ids)
    await settle()
    const kept = [...mail.checked]
    ;(document.activeElement as HTMLElement).blur()
    await shiftClick(row(ids[6]!))
    same([...kept, ids[6]!])
  })
  it('does not start at a row of another list, nor when the first is back', async () => {
    const { mail, ids } = await picked(2)
    mail.go('archive')
    await settle()
    mail.go('inbox')
    await settle()
    ;(document.activeElement as HTMLElement).blur()
    await shiftClick(row(ids[6]!))
    same([ids[6]!])
  })
  it('does not start at a row that has left and come back', async () => {
    const { mail, ids } = await picked(0, 2)
    await mail.apply({ type: 'archive' }, { ids: [ids[2]!] })
    await press('z')
    expect(mail.threads.map((t) => t.id)).toEqual(ids)
    const kept = [...mail.checked]
    ;(document.activeElement as HTMLElement).blur()
    await shiftClick(row(ids[6]!))
    same([...kept, ids[6]!])
  })
  it('starts at the row last selected, though another one is open', async () => {
    const { mail, ids } = await picked()
    await mail.open(ids[8]!)
    mail.toggle(ids[1]!)
    await settle()
    await shiftClick(row(ids[3]!))
    same(ids.slice(1, 4))
  })
  it('goes on from a row that Shift and an arrow reached', async () => {
    const { ids } = await picked()
    row(ids[1]!).focus()
    row(ids[1]!).dispatchEvent(
      new KeyboardEvent('keydown', { key: 'ArrowDown', shiftKey: true, bubbles: true }),
    )
    await settle()
    ;(control('Clear').element as HTMLElement).focus()
    await shiftClick(row(ids[5]!))
    same(ids.slice(1, 6))
  })
  it.each([
    ['down', 2, 5],
    ['up', 5, 2],
  ])('leaves the focus where it ended once it is cleared (%s)', async (_way, from, to) => {
    const { mail, ids } = await picked(from)
    await shiftClick(row(ids[to]!))
    ;(control('Clear').element as HTMLElement).focus()
    await click('Clear')
    expect(mail.checked.size).toBe(0)
    expect(document.activeElement).toBe(row(ids[to]!))
  })
  it('goes by where the focus is now, not before an earlier click', async () => {
    const { mail, ids } = await picked()
    row(ids[7]!).focus()
    row(ids[1]!).dispatchEvent(new MouseEvent('mousedown', { bubbles: true }))
    row(ids[1]!).click()
    await settle()
    mail.close()
    await settle()
    row(ids[4]!).focus()
    // Shift and Space press the row without the pointer.
    row(ids[4]!).dispatchEvent(new MouseEvent('click', { bubbles: true, shiftKey: true }))
    await settle()
    same([ids[4]!])
  })
  it('covers what a refresh brought in between', async () => {
    const { api, mail, ids } = await picked(1)
    await elsewhere(api, [ids[3]!], { type: 'archive' })
    await vi.waitFor(() => expect(mail.threads.some((t) => t.id === ids[3])).toBe(false))
    await settle()
    await shiftClick(row(ids[5]!))
    same([ids[1], ids[2], ids[4], ids[5]] as number[])
  })
})

describe('selecting all with a key', () => {
  const all = async (on: HTMLElement, init: KeyboardEventInit = { ctrlKey: true }) => {
    on.focus()
    const event = new KeyboardEvent('keydown', {
      key: 'a',
      bubbles: true,
      cancelable: true,
      ...init,
    })
    on.dispatchEvent(event)
    await settle()
    return event.defaultPrevented
  }
  const part = (selector: string) => document.querySelector<HTMLElement>(selector)!

  it.each([
    ['a row', '[data-row] > button'],
    ['a checkbox', '[data-row] [role=checkbox]'],
  ])('works from %s', async (_what, selector) => {
    const { mail } = await select(0)
    expect(await all(part(selector))).toBe(true)
    expect(mail.checked.size).toBe(mail.threads.length)
    expect(mail.openId).toBeNull()
    // Unlike the checkbox above the list, it never lets go.
    expect(await all(part(selector))).toBe(true)
    expect(mail.checked.size).toBe(mail.threads.length)
  })
  it('works from the bar', async () => {
    const { mail } = await select(1)
    expect(await all(control('Clear').element as HTMLElement)).toBe(true)
    expect(mail.checked.size).toBe(mail.threads.length)
  })
  it('is left to the system anywhere else', async () => {
    const { mail } = await select(0)
    expect(await all(control('Search mail').element as HTMLElement)).toBe(false)
    await mail.open(mail.threads[0]!.id)
    await settle()
    expect(await all(region('Reading pane') as HTMLElement)).toBe(false)
    await press('r')
    expect(await all(control('Message').element as HTMLElement)).toBe(false)
    ;(document.activeElement as HTMLElement).blur()
    expect(await all(document.body)).toBe(false)
    expect(mail.checked.size).toBe(0)
  })
  it('works without single-key shortcuts, and not without the key held', async () => {
    const { mail } = await select(0)
    await useSettings().update({ singleKeyShortcuts: false })
    await settle()
    await all(part('[data-row] > button'), {})
    expect(mail.checked.size).toBe(0)
    await all(part('[data-row] > button'))
    expect(mail.checked.size).toBe(mail.threads.length)
  })
  it('is in the palette and the shortcut sheet', async () => {
    const { mail } = await select(0)
    await press('k', { ctrlKey: true })
    await click(/^Select all shown/)
    expect(mail.checked.size).toBe(mail.threads.length)
    await press('Escape')
    await press('?')
    expect(document.querySelector('dialog')!.textContent).toContain('Select all shown')
  })
  it('is not offered where there is nothing to select', async () => {
    const { api, mail } = await select(0)
    const offered = () => useActions().can('selectAll')
    expect(offered()).toBe(true)
    mail.go('drafts')
    await settle()
    expect(offered()).toBe(false)
    mail.go('inbox')
    await settle()
    expect(offered()).toBe(true)
    const threads = api.threads
    api.threads = () => Promise.reject({ code: 'internal', message: 'No.', retryable: true })
    await mail.refresh()
    expect(offered()).toBe(false)
    api.threads = threads
    mail.filter({ search: 'nothing-has-this-word' })
    await settle()
    expect(offered()).toBe(false)
  })
})
