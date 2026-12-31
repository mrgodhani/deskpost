import { describe, expect, it, vi } from 'vitest'
import { COMMANDS, type CommandInfo } from '@/lib/commands'
import type { ThreadAction } from '@/lib/types'
import { useActions } from '@/stores/actions'
import { useAi } from '@/stores/ai'
import { useCompose } from '@/stores/compose'
import { useMail, type Place } from '@/stores/mail'
import { useUi } from '@/stores/ui'
import { click, control, press, settle, start, text } from './helpers'

const offered = () =>
  [...document.querySelectorAll('[role=option]')].map((o) => o.textContent!.trim())

const DAY = 86_400_000

/** What can be done with whole conversations, wherever it is shown. */
describe('the offers for conversations', () => {
  const names = (ids: number[]) =>
    useActions()
      .offers(ids, 'row')
      .map((offer) => offer.name)
  const plain = ['Favourite', 'Mark as unread', 'Change category']
  const snooze: ThreadAction = { type: 'snooze', until: Date.now() + DAY }

  /** Two conversations that are read and no favourites, after these actions on them. */
  async function two(place: Place, first: ThreadAction[], second: ThreadAction[] = first) {
    const { api } = await start()
    const mail = useMail()
    const ids = mail.threads.slice(0, 2).map((t) => t.id)
    await api.apply(ids, { type: 'markRead' })
    await api.apply(ids, { type: 'unfavourite' })
    for (const action of first) await api.apply([ids[0]!], action)
    for (const action of second) await api.apply([ids[1]!], action)
    mail.go(place)
    // Only a search shows mail from several places together.
    if (first !== second) mail.filter({ search: 'e' })
    await settle()
    expect(mail.threads.map((t) => t.id)).toEqual(expect.arrayContaining(ids))
    return { api, mail, ids }
  }

  it.each<[string, Place, ThreadAction[], string[]]>([
    ['the inbox', 'inbox', [], ['Archive', 'Delete', 'Mark as junk', 'Snooze', ...plain]],
    [
      'Archive',
      'archive',
      [{ type: 'archive' }],
      ['Move to Inbox', 'Delete', 'Mark as junk', ...plain],
    ],
    ['Trash', 'trash', [{ type: 'delete' }], ['Move to Inbox', 'Delete for good', ...plain]],
    ['Junk', 'junk', [{ type: 'junk' }], ['Move to Inbox', 'Delete for good', ...plain]],
    [
      'Snoozed',
      'snoozed',
      [snooze],
      ['Archive', 'Delete', 'Mark as junk', 'Bring back now', ...plain],
    ],
    [
      'Favourites, unread',
      'favourites',
      [{ type: 'favourite' }, { type: 'markUnread' }],
      [
        ...['Archive', 'Delete', 'Mark as junk', 'Snooze'],
        ...['Remove from Favourites', 'Mark as read', 'Change category'],
      ],
    ],
  ])('follow from where the mail is and what it is (%s)', async (_what, place, actions, all) => {
    const { ids } = await two(place, actions)
    expect(names([ids[0]!])).toEqual(all)
    expect(names(ids)).toEqual(all)
  })
  it.each<[string, ThreadAction[], string, string]>([
    ['snoozed', [snooze], 'Snooze', 'Bring back now'],
    ['a favourite', [{ type: 'favourite' }], 'Favourite', 'Remove from Favourites'],
    ['unread', [{ type: 'markUnread' }], 'Mark as read', 'Mark as unread'],
  ])('take several together when only one is %s', async (_what, first, there, gone) => {
    const { ids } = await two('inbox', first, [])
    expect(names(ids)).toContain(there)
    expect(names(ids)).not.toContain(gone)
  })
  it('are none without a conversation, and few for one that is not known yet', async () => {
    await start()
    expect(names([])).toEqual([])
    expect(names([99_999])).toEqual(['Delete', ...plain])
  })
  it('carry the key, the danger and whether they are pressed', async () => {
    const { mail, ids } = await two('inbox', [{ type: 'favourite' }])
    const { offers } = useActions()
    const seen = () =>
      Object.fromEntries(offers(ids, 'row').map((o) => [o.id, [o.keys, o.danger, o.pressed]]))
    expect(seen()).toMatchObject({
      archive: ['E', undefined, undefined],
      favourite: ['S', undefined, true],
      unread: ['U', undefined, undefined],
    })
    await mail.apply({ type: 'unfavourite' }, { ids })
    expect(seen()).toMatchObject({ favourite: ['S', undefined, false] })
    await mail.apply({ type: 'delete' }, { ids })
    mail.go('trash')
    await settle()
    expect(seen()).toMatchObject({
      moveToInbox: [undefined, undefined, undefined],
      deleteForGood: [undefined, true, undefined],
    })
  })
  it('act on what they were asked for, whatever is open or selected by then', async () => {
    const { api, mail, ids } = await two('inbox', [])
    const offers = useActions().offers(ids, 'row')
    const other = mail.threads.find((t) => !ids.includes(t.id))!.id
    await mail.open(other)
    mail.toggle(other)
    const apply = vi.spyOn(api, 'apply')
    for (const id of ['favourite', 'unread', 'archive'] as const) {
      offers.find((offer) => offer.id === id)!.run()
      await settle()
    }
    const types = ['favourite', 'markUnread', 'archive']
    expect(apply.mock.calls).toEqual(types.map((type) => [ids, { type }]))
  })
  it('open one menu at a time, and only the place it belongs to closes it', async () => {
    const { mail, ids } = await two('inbox', [])
    await mail.open(ids[0]!)
    await settle()
    const actions = useActions()
    actions.offerOf('snooze')!.run()
    expect(actions.menuAt('toolbar')).toEqual({ id: 'snooze', at: 'toolbar', ids: [ids[0]] })
    actions.offerOf('categorize')!.run()
    expect(actions.menuAt('toolbar')!.id).toBe('categorize')
    actions.shut('row')
    expect(actions.menuAt('toolbar')).not.toBeNull()
    actions.shut('toolbar')
    expect(actions.menuAt('toolbar')).toBeNull()
  })
  it('are none for a selection that cannot be seen', async () => {
    const { api, mail, ids } = await two('inbox', [])
    mail.toggle(ids[0]!)
    const actions = useActions()
    expect(actions.offerOf('archive')).toBeDefined()
    api.threads = () => Promise.reject({ code: 'internal', message: 'No.', retryable: true })
    await mail.refresh()
    expect(actions.offerOf('archive')).toBeUndefined()
    expect(actions.can('archive')).toBe(false)
  })
})

describe('shortcuts agree with the toolbar', () => {
  it('removes a favourite with S when a search no longer lists it', async () => {
    const { api } = await start()
    const mail = useMail()
    const id = mail.threads.find((t) => !t.favourite)!.id
    await mail.open(id)
    await press('s')
    mail.filter({ search: 'nothing-has-this-word' })
    await settle()
    expect(mail.threads).toHaveLength(0)
    control(/^Remove from Favourites/)
    const apply = vi.spyOn(api, 'apply')
    await press('s')
    expect(apply).toHaveBeenCalledWith([id], { type: 'unfavourite' })
  })

  it('does not keep a snooze menu waiting for the next conversation', async () => {
    await start()
    const mail = useMail()
    const [first, second] = mail.threads
    await mail.apply({ type: 'snooze', until: Date.now() + 86_400_000 }, { ids: [first!.id] })
    mail.filter({ search: 'e' })
    await settle()
    await mail.open(first!.id)
    await settle()
    await press('h')
    await mail.open(second!.id)
    await settle()
    expect(text()).not.toContain('Tomorrow morning')
    await press('h')
    expect(text()).toContain('Tomorrow morning')
  })

  it.each([
    ['r', 'reply'],
    ['a', 'replyAll'],
    ['f', 'forward'],
  ])('answers the open conversation while others are selected (%s)', async (key, kind) => {
    await start()
    const mail = useMail()
    const [first, second] = mail.threads
    await mail.open(first!.id)
    mail.toggle(second!.id)
    await settle()
    await press(key)
    const { draft } = useCompose()
    expect(draft!.kind).toBe(kind)
    expect(mail.detail!.messages.map((m) => m.id)).toContain(draft!.sourceMessageId)
    expect([...mail.checked]).toEqual([second!.id])
  })
  it('answers nothing in one column, where the message is off screen', async () => {
    vi.stubGlobal('innerWidth', 640)
    await start()
    const mail = useMail()
    const [first, second] = mail.threads
    await mail.open(first!.id)
    mail.toggle(second!.id)
    await settle()
    for (const key of ['r', 'a', 'f', 'i']) await press(key)
    expect(useCompose().draft).toBeNull()
    expect(useAi().isOpen).toBe(false)
    vi.unstubAllGlobals()
  })
})

describe('command palette', () => {
  it('offers only what can be done here', async () => {
    await start()
    const mail = useMail()
    const ui = useUi()
    await mail.apply({ type: 'delete' }, { ids: [mail.threads[0]!.id] })
    mail.go('trash')
    await settle()
    await mail.open(mail.threads[0]!.id)
    ui.palette = true
    await settle()
    expect(offered()).toContain('ReplyR')
    for (const gone of ['ArchiveE', 'Delete#', 'Mark as junk!', 'SnoozeH'])
      expect(offered()).not.toContain(gone)
  })

  /** Opens it over the first conversation of a folder, after this action on that one. */
  async function over(place: Place, action: ThreadAction) {
    const { api } = await start()
    const mail = useMail()
    const { id } = mail.threads[0]!
    await api.apply([id], action)
    mail.go(place)
    await settle()
    // Selected and not opened, as that would mark it as read.
    mail.toggle(id)
    useUi().palette = true
    await settle()
    return { api, mail, id }
  }
  const type = (words: string) =>
    control('Type an action or search your mail').setValue(words).then(settle)

  it.each<[string, ThreadAction, string, string]>([
    ['unread', { type: 'markUnread' }, 'Mark as readU', 'Mark as unreadU'],
    ['read', { type: 'markRead' }, 'Mark as unreadU', 'Mark as readU'],
    ['a favourite', { type: 'favourite' }, 'Remove from FavouritesS', 'FavouriteS'],
    ['no favourite', { type: 'unfavourite' }, 'FavouriteS', 'Remove from FavouritesS'],
  ])('says what a command does to mail that is %s', async (_what, action, name, other) => {
    await over('inbox', action)
    expect(offered()).toContain(name)
    expect(offered()).not.toContain(other)
  })
  it('finds a command by its other name, and does what it shows', async () => {
    const { api, id } = await over('inbox', { type: 'markUnread' })
    await type('mark as unread')
    expect(offered()[0]).toBe('Mark as readU')
    const apply = vi.spyOn(api, 'apply')
    await click('Mark as readU')
    expect(apply.mock.calls).toEqual([[[id], { type: 'markRead' }]])
  })
  it.each<[Place, ThreadAction, string, ThreadAction]>([
    ['archive', { type: 'archive' }, 'Move to Inbox', { type: 'moveToInbox' }],
    ['trash', { type: 'delete' }, 'Move to Inbox', { type: 'moveToInbox' }],
    [
      'snoozed',
      { type: 'snooze', until: Date.now() + DAY },
      'Bring back now',
      { type: 'unsnooze' },
    ],
  ])('brings mail back, without a key (%s)', async (place, before, name, action) => {
    const { api, id } = await over(place, before)
    const apply = vi.spyOn(api, 'apply')
    await click(name)
    expect(apply.mock.calls).toEqual([[[id], action]])
    expect(useUi().palette).toBe(false)
  })
  it('asks before it deletes for good', async () => {
    const { api, id } = await over('trash', { type: 'delete' })
    const apply = vi.spyOn(api, 'apply')
    await click('Delete for good')
    expect(text()).toContain('1 conversation will be removed')
    expect(apply).not.toHaveBeenCalled()
    await click('Delete for good', document.querySelector('dialog')!)
    expect(apply.mock.calls).toEqual([[[id], { type: 'deleteForever' }]])
  })
  it('offers none of the three in the inbox, and the shortcut sheet never', async () => {
    await over('inbox', { type: 'markRead' })
    const three = ['Move to Inbox', 'Delete for good', 'Bring back now']
    for (const name of three) expect(offered()).not.toContain(name)
    useUi().palette = false
    await settle()
    await press('?')
    const sheet = document.querySelector('dialog')!.textContent!
    expect(sheet).toContain('Archive')
    for (const name of three) expect(sheet).not.toContain(name)
  })
  it('leaves no menu for later when it was asked for over Settings', async () => {
    await start()
    const mail = useMail()
    const ui = useUi()
    await mail.open(mail.threads[0]!.id)
    ui.openSettings()
    ui.palette = true
    await settle()
    await click('SnoozeH')
    ui.screen = 'mail'
    await settle()
    expect(document.querySelector('[role=menu]')).toBeNull()
  })
  it('deletes nothing for good from over Settings, where the mail is not in sight', async () => {
    const { api } = await start()
    const mail = useMail()
    const ui = useUi()
    await api.apply([mail.threads[0]!.id], { type: 'delete' })
    mail.go('trash')
    await settle()
    await mail.open(mail.threads[0]!.id)
    ui.palette = true
    await settle()
    expect(offered()).toContain('Delete for good')
    ui.palette = false
    ui.openSettings()
    ui.palette = true
    await settle()
    expect(offered()).toContain('Move to Inbox')
    expect(offered()).not.toContain('Delete for good')
  })
})

describe.each(['drafts', 'scheduled'] as const)('without a list, in %s', (place) => {
  it('opens, reads and changes no mail of the list before it', async () => {
    const { api } = await start()
    const mail = useMail()
    const row = document.querySelector<HTMLElement>('[data-row] > button:not([role])')!
    row.focus()
    mail.go(place)
    await settle()
    const apply = vi.spyOn(api, 'apply')
    for (const step of ['j', 'k'])
      for (const key of [step, 'x', 'e', '#', '!', 's', 'u', 'h', 'l', 'r', 'i']) {
        await press(key)
        expect(mail.openId, key).toBeNull()
      }
    expect(mail.checked.size).toBe(0)
    expect(apply).not.toHaveBeenCalled()
  })
  it('offers nothing for a conversation in the palette', async () => {
    await start()
    const row = document.querySelector<HTMLElement>('[data-row] > button:not([role])')!
    row.focus()
    useMail().go(place)
    await settle()
    useUi().palette = true
    await settle()
    expect(offered()).toContain('Go to InboxGI')
    const groups = Object.values(COMMANDS) as CommandInfo[]
    const gone = groups.filter((c) => c.group === 'Message').map((c) => c.label)
    for (const label of [...gone, 'Next conversation', 'Previous conversation', 'Select'])
      expect(offered().filter((o) => o.startsWith(label))).toEqual([])
  })
})

describe('undo after deleting a rule', () => {
  it('brings the rule back with Z, not the mail before it', async () => {
    const { api } = await start()
    const mail = useMail()
    const ui = useUi()
    const undo = vi.spyOn(api, 'undo')
    await mail.apply({ type: 'archive' }, { ids: [mail.threads[0]!.id] })
    ui.openSettings('sorting')
    await settle()
    const before = await api.rules()
    await click('Delete rule')
    expect(await api.rules()).toHaveLength(before.length - 1)
    ui.screen = 'mail'
    await settle()
    await press('z')
    expect(await api.rules()).toHaveLength(before.length)
    expect(undo).not.toHaveBeenCalled()
  })
})
