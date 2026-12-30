import { describe, expect, it, vi } from 'vitest'
import { COMMANDS, type CommandInfo } from '@/lib/commands'
import { useAi } from '@/stores/ai'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import { useUi } from '@/stores/ui'
import { click, control, press, settle, start, text } from './helpers'

const offered = () =>
  [...document.querySelectorAll('[role=option]')].map((o) => o.textContent!.trim())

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
