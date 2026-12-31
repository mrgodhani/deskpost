import { describe, expect, it, vi } from 'vitest'
import type { Backend } from '@/lib/api'
import { createSampleBackend } from '@/lib/sample/backend'
import type { ThreadAction, ThreadCan, ThreadList, View } from '@/lib/types'
import { useActions } from '@/stores/actions'
import { useMail } from '@/stores/mail'
import { useUi } from '@/stores/ui'
import { click, control, press, region, settle, start, text } from './helpers'

const DAY = 86_400_000
const names = (scope: Element) =>
  [...scope.querySelectorAll('button')].map((b) => b.getAttribute('aria-label'))
const toolbar = () => names(region('Conversation actions'))
const bar = () => region('Actions for selected conversations')

/** Starts in this folder, where the sample has one conversation. */
async function folder(place: 'sent' | 'archive') {
  const { api } = await start()
  const mail = useMail()
  mail.go(place)
  await settle()
  const id = mail.threads[0]!.id
  await mail.open(id)
  await settle()
  return { api, mail, id }
}

describe('what is offered follows from where the mail is', () => {
  it('offers nothing for mail in Sent that would do nothing', async () => {
    const { api, mail, id } = await folder('sent')
    const offers = toolbar()
    expect(offers).toEqual(expect.arrayContaining(['Delete', 'Favourite']))
    for (const none of ['Archive', 'Move to Inbox', 'Mark as junk', 'Snooze'])
      expect(offers).not.toContain(none)
    const apply = vi.spyOn(api, 'apply')
    for (const key of ['e', '!', 'h']) await press(key)
    expect(apply).not.toHaveBeenCalled()
    expect(mail.openId).toBe(id)
    expect(text()).not.toContain('Tomorrow morning')
  })
  it('keeps one Tab stop in the bar when its first action is missing', async () => {
    const { mail, id } = await folder('sent')
    mail.toggle(id)
    await settle()
    expect(names(bar())).toEqual(['Delete', 'Favourite', 'Mark as unread', 'Change category'])
    const stops = [...bar().querySelectorAll('button')].filter((b) => b.tabIndex === 0)
    expect(stops.map((b) => b.getAttribute('aria-label'))).toEqual(['Delete'])
  })
  it('offers to archive when that does something for one of them', async () => {
    const { api } = await start()
    const mail = useMail()
    const inbox = mail.threads[0]!.id
    const { items } = await api.threads({ ...ALL, view: 'sent', cursor: null, limit: 1 })
    const sent = items[0]!.id
    await api.apply([inbox, sent], { type: 'favourite' })
    mail.go('favourites')
    await settle()
    const offered = (ids: number[]) =>
      useActions()
        .offers(ids, 'row')
        .map((offer) => offer.id)
    const marks = ['favourite', 'unread', 'categorize']
    expect(offered([sent])).toEqual(['delete', ...marks])
    expect(offered([sent, inbox])).toEqual(['archive', 'delete', 'junk', 'snooze', ...marks])
    await mail.apply({ type: 'archive' }, { ids: [sent, inbox] })
    // One of the two, and it is still a favourite.
    expect(text()).toContain('Conversation archived')
    expect(mail.threads.map((t) => t.id)).toEqual(expect.arrayContaining([sent, inbox]))
    expect(offered([sent, inbox])).toEqual(['moveToInbox', 'delete', 'junk', ...marks])
  })
  it('brings archived mail back from a search, where it stays', async () => {
    const { mail, id } = await folder('archive')
    const { subject } = mail.threads[0]!
    mail.go('inbox')
    mail.filter({ search: subject })
    await settle()
    await mail.open(id)
    await settle()
    await click('Move to Inbox', region('Conversation actions'))
    expect(mail.openId).toBe(id)
    expect(mail.threads.map((t) => t.id)).toContain(id)
    expect(toolbar()).toContain('Archive')
  })
  it('does not offer to archive in Archive what has a deleted message', async () => {
    const { api } = await start()
    const mail = useMail()
    const threads = api.threads
    api.threads = async (query) => {
      const page = await threads(query)
      const can = { archive: true, moveToInbox: true, junk: true, snooze: false }
      return { ...page, items: page.items.map((t) => ({ ...t, can })) }
    }
    mail.go('archive')
    await settle()
    const offered = useActions().offers([mail.threads[0]!.id], 'row')
    expect(offered.map((offer) => offer.id).slice(0, 2)).toEqual(['moveToInbox', 'delete'])
  })
})

describe('an action that changes nothing', () => {
  it.each([{ type: 'archive' }, { type: 'junk' }] as const)(
    'leaves everything as it is and says so ($type)',
    async (action) => {
      const { api, mail, id } = await folder('sent')
      // Another conversation, which must not come up in its place.
      const inbox = await api.threads({ ...ALL, view: 'inbox', cursor: null, limit: 1 })
      const other = inbox.items[0]!.id
      await api.apply([id, other], { type: 'favourite' })
      mail.go('favourites')
      await settle()
      await mail.open(id)
      mail.toggle(id)
      await settle()
      const rows = mail.threads.map((t) => [t.id, t.unread])
      const undo = useUi().lastUndo
      await mail.apply(action)
      expect(mail.threads.map((t) => [t.id, t.unread])).toEqual(rows)
      expect(mail.openId).toBe(id)
      expect([...mail.checked]).toEqual([id])
      expect(useUi().toasts.map((t) => [t.text, t.action])).toEqual([
        ['Nothing changed', undefined],
      ])
      expect(useUi().lastUndo).toBe(undo)
    },
  )
  it('keeps what was read in the Unread list when it is marked as read again', async () => {
    await start()
    const mail = useMail()
    mail.filter({ unread: true })
    await settle()
    const [first, second] = mail.threads.map((t) => t.id)
    await mail.open(first!)
    mail.toggle(first!)
    await mail.open(second!)
    await mail.apply({ type: 'markRead' }, { ids: [first!] })
    expect(text()).toContain('Nothing changed')
    expect(mail.threads.map((t) => t.id)).toEqual(expect.arrayContaining([first, second]))
    expect([...mail.checked]).toEqual([first])
  })
})

describe('what an action took out of the list', () => {
  /** Starts in Favourites with three conversations there, the first of them open. */
  async function favourites() {
    const { api } = await start()
    const mail = useMail()
    await api.apply(
      mail.threads.slice(0, 3).map((t) => t.id),
      { type: 'favourite' },
    )
    mail.go('favourites')
    await settle()
    const ids = mail.threads.map((t) => t.id)
    await mail.open(ids[0]!)
    await settle()
    return { api, mail, ids }
  }
  it('goes on to the next conversation where mail was cleared away', async () => {
    const { mail, ids } = await favourites()
    await press('e')
    expect(mail.openId).toBe(ids[0])
    await press('#')
    await settle()
    expect(mail.threads.map((t) => t.id)).toEqual(ids.slice(1))
    expect(mail.openId).toBe(ids[1])
  })
  it.each([false, true])('goes on reading what is no longer a favourite (%s)', async (unread) => {
    const { api, mail, ids } = await favourites()
    if (unread) {
      await api.apply(ids, { type: 'markUnread' })
      mail.filter({ unread: true })
      await settle()
      await mail.open(ids[0]!)
    }
    await press('s')
    expect(mail.threads.map((t) => t.id)).toEqual(ids.slice(1))
    expect(mail.openId).toBe(ids[0])
  })
  it('goes on reading what got a category that the list does not show', async () => {
    await start()
    const mail = useMail()
    mail.filter({ category: mail.threads[0]!.categoryId })
    await settle()
    const id = mail.threads[0]!.id
    await mail.open(id)
    await mail.apply({ type: 'categorize', categoryId: null, learn: false })
    expect(mail.threads.some((t) => t.id === id)).toBe(false)
    expect(mail.openId).toBe(id)
  })
  it.each(['e', '#'])('opens nothing in place of mail that had no row (%s)', async (key) => {
    const { api } = await start()
    const mail = useMail()
    await api.apply(
      mail.threads.slice(0, 3).map((t) => t.id),
      { type: 'markUnread' },
    )
    mail.filter({ search: 'is:unread' })
    await settle()
    const id = mail.threads[1]!.id
    await mail.open(id)
    await mail.refresh()
    await settle()
    // It has been read, so the search no longer finds it.
    const rows = mail.threads.map((t) => [t.id, t.unread])
    expect(rows.length).toBeGreaterThan(1)
    expect(rows.map(([row]) => row)).not.toContain(id)
    await press(key)
    await settle()
    expect(mail.openId).toBe(id)
    expect(mail.threads.map((t) => [t.id, t.unread])).toEqual(rows)
  })
  it('goes on reading what was archived after it was no longer a favourite', async () => {
    const { mail, ids } = await favourites()
    await press('s')
    await press('e')
    await settle()
    expect(text()).toContain('Conversation archived')
    expect(mail.openId).toBe(ids[0])
    expect(mail.threads.map((t) => t.id)).toEqual(ids.slice(1))
  })
  it('closes mail without a row once it is deleted for good', async () => {
    const { api } = await start()
    const mail = useMail()
    const ids = mail.threads.slice(0, 3).map((t) => t.id)
    await api.apply(ids, { type: 'delete' })
    mail.go('trash')
    await settle()
    await mail.open(ids[0]!)
    mail.filter({ search: 'nothing has these words' })
    await settle()
    expect(mail.threads).toEqual([])
    expect(mail.openId).toBe(ids[0])
    await mail.apply({ type: 'deleteForever' })
    await settle()
    expect(mail.openId).toBeNull()
  })
  it('keeps the focus where Archive was when Move to Inbox takes its place', async () => {
    const { mail, ids } = await favourites()
    const archive = control('Archive', region('Conversation actions')).element as HTMLElement
    archive.focus()
    archive.click()
    await settle()
    expect(mail.openId).toBe(ids[0])
    expect(document.activeElement?.getAttribute('aria-label')).toBe('Move to Inbox')
    expect(region('Conversation actions').contains(document.activeElement)).toBe(true)
  })
  it('is asked about the list it was in, though another is shown by then', async () => {
    const { api, mail, ids } = await favourites()
    const listed = vi.spyOn(api, 'listed')
    const done = mail.apply({ type: 'delete' })
    mail.go('trash')
    await done
    await settle()
    expect(listed.mock.calls[0]![0]).toMatchObject({ view: 'favourites' })
    expect(mail.threads.map((t) => t.id)).toContain(ids[0])
    expect(mail.openId).toBeNull()
  })
  it('still offers Undo when the list cannot be asked', async () => {
    const { api, mail, ids } = await favourites()
    api.listed = () => Promise.reject({ code: 'internal', message: 'Out of reach.' })
    await mail.apply({ type: 'delete' })
    expect(text()).toContain('Out of reach.')
    expect(mail.threads.map((t) => t.id)).toEqual(ids.slice(1))
    await press('z')
    expect(mail.threads.map((t) => t.id)).toEqual(ids)
  })
})

const ALL = { accountId: null, categoryId: null, search: null, unreadOnly: false }
const VIEWS: View[] = ['inbox', 'favourites', 'snoozed', 'sent', 'archive', 'trash', 'junk']
const items = async (api: Backend, view: View, more: Partial<ThreadList> = {}) =>
  (await api.threads({ ...ALL, ...more, view, cursor: null, limit: 200 })).items

describe('the sample mailbox, like the store', () => {
  const until = Date.now() + DAY
  const actions: [keyof ThreadCan, ThreadAction][] = [
    ['archive', { type: 'archive' }],
    ['moveToInbox', { type: 'moveToInbox' }],
    ['junk', { type: 'junk' }],
    ['snooze', { type: 'snooze', until }],
  ]
  it.each<[string, ThreadAction | null]>([
    ['as it is', null],
    ['in Trash', { type: 'delete' }],
    ['snoozed', { type: 'snooze', until: until - 1 }],
  ])('says what can be done exactly when that changes something (%s)', async (_what, first) => {
    const fresh = async () => {
      const api = createSampleBackend()
      const all = (await Promise.all(VIEWS.map((view) => items(api, view)))).flat()
      if (first)
        await api.apply(
          all.map((t) => t.id),
          first,
        )
      return { api, ids: [...new Set(all.map((t) => t.id))] }
    }
    for (const [what, action] of actions) {
      const { api, ids } = await fresh()
      expect(ids.length).toBeGreaterThan(15)
      for (const id of ids) {
        const { summary } = await api.thread(id)
        const { changed, undoToken } = await api
          .apply([id], action)
          .catch(() => ({ changed: [], undoToken: null }))
        expect([id, what, changed]).toEqual([id, what, summary.can[what] ? [id] : []])
        expect(undoToken !== null).toBe(changed.length > 0)
      }
    }
  })
  it('refuses to snooze what is not in the inbox', async () => {
    const api = createSampleBackend()
    const [archived] = await items(api, 'archive')
    const [other] = await items(api, 'inbox')
    const snooze = { type: 'snooze', until } as const
    await expect(api.apply([archived!.id], snooze)).rejects.toMatchObject({ code: 'not_in_inbox' })
    expect((await api.apply([archived!.id, other!.id], snooze)).changed).toEqual([other!.id])
  })
  it('puts back only what changed, and ends a snooze when mail is filed', async () => {
    const api = createSampleBackend()
    const [sent] = await items(api, 'sent')
    const [first] = await items(api, 'inbox')
    await api.apply([first!.id], { type: 'snooze', until })
    const { changed, undoToken } = await api.apply([sent!.id, first!.id], { type: 'archive' })
    expect(changed).toEqual([first!.id])
    expect(await items(api, 'snoozed')).toEqual([])
    await api.undo(undoToken!)
    expect((await items(api, 'snoozed')).map((t) => t.id)).toEqual([first!.id])
  })
  it('brings what you wrote back from Trash to Sent', async () => {
    const api = createSampleBackend()
    const [sent] = await items(api, 'sent')
    await api.apply([sent!.id], { type: 'delete' })
    await api.apply([sent!.id], { type: 'moveToInbox' })
    expect((await items(api, 'sent')).map((t) => t.id)).toEqual([sent!.id])
  })
  it('says which conversations are in a list, as the list does', async () => {
    const api = createSampleBackend()
    const ids = Array.from({ length: 40 }, (_, i) => i + 1)
    for (const view of VIEWS)
      for (const more of [
        {},
        { unreadOnly: true },
        { accountId: 'home' },
        { search: 'is:unread' },
        { categoryId: 'clients' },
      ]) {
        const shown = (await items(api, view, more)).map((t) => t.id)
        const listed = await api.listed({ ...ALL, ...more, view }, ids)
        expect(new Set(listed)).toEqual(new Set(shown))
      }
  })
})
