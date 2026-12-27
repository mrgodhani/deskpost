import { describe, expect, it, vi } from 'vitest'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import { useSettings } from '@/stores/settings'
import { click, control, fill, press, region, settle, start, text } from './helpers'

const rows = () => [...document.querySelectorAll('li[aria-posinset]')]
const row = (subject: string) => rows().find((r) => r.textContent!.includes(subject))!
const offline = { code: 'offline', message: 'You are offline.', retryable: true }

describe('conversation list', () => {
  it('says out loud what a row shows, including what is only colour', async () => {
    await start()
    const label = row('Invoice 2041').querySelector('button')!.getAttribute('aria-label')!
    expect(label).toContain('Unread, Halden Studio, Invoice 2041 is due Friday')
    expect(label).toContain('in Money')
  })
  it('opens a row and selects without opening', async () => {
    await start()
    const mail = useMail()
    await click(/Invoice 2041/, row('Invoice 2041'))
    expect(mail.detail!.summary.subject).toBe('Invoice 2041 is due Friday')
    const box = row('Thursday call').querySelector('[role=checkbox], input[type=checkbox]')!
    ;(box as HTMLElement).click()
    await settle()
    expect(mail.checked.size).toBe(1)
    await click('Select all shown')
    expect(mail.checked.size).toBe(mail.threads.length)
    await click('Clear')
    expect(mail.checked.size).toBe(0)
  })
  it('hides the preview line in compact density', async () => {
    await start()
    expect(row('Contract redline').textContent).toContain('Two edits are left')
    await useSettings().update({ density: 'compact' })
    await settle()
    expect(row('Contract redline').textContent).not.toContain('Two edits are left')
  })
  it('names the category in compact density too, not only by colour', async () => {
    await start()
    await useSettings().update({ density: 'compact' })
    await settle()
    const mail = useMail()
    const sorted = mail.threads.find((t) => t.categoryId)!
    const row = document.querySelectorAll('[aria-label="Conversations"] li')[
      mail.threads.indexOf(sorted)
    ]!
    const visible = [...row.querySelectorAll('span')].filter((s) => !s.closest('.sr-only'))
    expect(visible.map((s) => s.textContent!.trim())).toContain(
      mail.categoryById.get(sorted.categoryId!)!.name,
    )
  })
  it('searches as you type and clears again', async () => {
    await start()
    await press('/')
    expect(document.activeElement).toBe(control('Search mail').element)
    await fill('Search mail', 'invoice 2041')
    await vi.waitFor(() => expect(rows()).toHaveLength(1))
    expect(text()).toContain('Search results')
    await click(/^Clear search/)
    expect(rows().length).toBeGreaterThan(1)
  })
  it('explains a list that will not load, then retries', async () => {
    const { api } = await start()
    const threads = api.threads
    api.threads = () => Promise.reject(offline)
    useMail().go('archive')
    await settle()
    expect(text()).toContain('The list could not be loaded')
    api.threads = threads
    useMail().go('inbox')
    await settle()
    expect(rows().length).toBeGreaterThan(1)
  })
  it('offers a way out of an empty unread filter', async () => {
    await start()
    useMail().go('sent')
    useMail().filter({ unread: true })
    await settle()
    await click('Show all')
    expect(useMail().unreadOnly).toBe(false)
  })
})

describe('toolbar in a narrow window', () => {
  it('moves the less common actions into the More menu', async () => {
    let resize: (width: number) => void = () => {}
    vi.stubGlobal(
      'ResizeObserver',
      class {
        constructor(done: (e: { contentRect: { width: number } }[]) => void) {
          resize = (width) => done([{ contentRect: { width } }])
        }
        observe() {}
        unobserve() {}
        disconnect() {}
      },
    )
    await start()
    await press('j')
    const bar = region('Conversation actions')
    expect(bar.querySelector('[aria-label="Forward"]')).not.toBeNull()
    resize(400)
    await settle()
    expect(bar.querySelector('[aria-label="Forward"]')).toBeNull()
    const menu = () => document.querySelector('[role=menu]')
    await click('More actions')
    expect(menu()).not.toBeNull()
    // It goes with its button, and does not come back with it.
    for (const width of [900, 400]) {
      resize(width)
      await settle()
      expect(menu()).toBeNull()
    }
    // Nor does it stay for another conversation.
    await click('More actions')
    useMail().step(1)
    await settle()
    expect(menu()).toBeNull()
    await click('More actions')
    await click(/^Forward/, region('More actions').ownerDocument.querySelector('[role=menu]')!)
    expect(useCompose().draft!.kind).toBe('forward')
    vi.unstubAllGlobals()
  })
})

describe('menus and hints', () => {
  it('can be used from the keyboard and returns focus on Escape', async () => {
    await start()
    await press('j')
    await press('l')
    const menu = document.querySelector('[role=menu]')!
    const key = async (name: string) => {
      document.activeElement!.dispatchEvent(
        new KeyboardEvent('keydown', { key: name, bubbles: true, cancelable: true }),
      )
      await settle()
    }
    const first = document.activeElement
    expect(menu.contains(first)).toBe(true)
    await key('ArrowDown')
    expect(document.activeElement).not.toBe(first)
    await key('Home')
    expect(document.activeElement).toBe(first)
    await key('ArrowUp')
    await key('End')
    await key('Escape')
    expect(document.querySelector('[role=menu]')).toBeNull()
    expect(document.activeElement!.getAttribute('aria-label')).toBe('Change category')
  })
  it('says which items are choices and which buttons are switches', async () => {
    await start()
    await press('j')
    const roles = (menu: string) =>
      new Set([...region(menu).querySelectorAll('button[role]')].map((b) => b.getAttribute('role')))
    await press('h')
    expect(roles('Snooze until')).toEqual(new Set(['menuitem']))
    document.body.dispatchEvent(new Event('pointerdown', { bubbles: true }))
    await settle()
    await press('l')
    const chosen = region('Category').querySelectorAll('[role=menuitemradio]')
    expect(chosen).toHaveLength(useMail().categories.length)
    expect([...chosen].filter((c) => c.getAttribute('aria-checked') === 'true')).toHaveLength(1)
    const toolbar = region('Conversation actions')
    expect(control('Reply', toolbar).attributes('aria-pressed')).toBeUndefined()
    expect(control('Settings').attributes('aria-pressed')).toBeUndefined()
    const favourite = () => control(/^(Remove from )?Favourites?$/, toolbar)
    expect(favourite().attributes('aria-pressed')).toBe('true')
    await press('s')
    expect(favourite().attributes('aria-pressed')).toBe('false')
  })
  it('sorts future mail only when asked again', async () => {
    await start()
    const learn = 'Sort future mail from this sender the same way'
    await press('j')
    await press('l')
    await control(learn).setValue(true)
    await click('Travel', region('Category'))
    await press('l')
    expect((control(learn).element as HTMLInputElement).checked).toBe(false)
  })
  it('closes when the person clicks elsewhere', async () => {
    await start()
    await press('j')
    await press('h')
    document.body.dispatchEvent(new Event('pointerdown', { bubbles: true }))
    await settle()
    expect(document.querySelector('[role=menu]')).toBeNull()
  })
  it('takes a chosen date, but not one in the past', async () => {
    await start()
    const mail = useMail()
    await press('j')
    const id = mail.openId
    await press('h')
    const field = control('Choose a date and time')
    await field.setValue('2001-01-01T09:00')
    field.element.closest('form')!.dispatchEvent(new Event('submit', { cancelable: true }))
    await settle()
    expect(mail.openId).toBe(id)
    await field.setValue('2099-01-01T09:00')
    field.element.closest('form')!.dispatchEvent(new Event('submit', { cancelable: true }))
    await settle()
    expect(mail.threads.some((t) => t.id === id)).toBe(false)
  })
})

describe('signature on AI drafts', () => {
  it('replaces the sign-off instead of repeating the name', async () => {
    await start()
    await press('j')
    await useCompose().respond('reply', undefined, 'Agreed.\n\nBest,\nSam')
    expect(useCompose().draft!.body).toBe('Agreed.\n\nBest,\n\nSam Okafor\nOkafor Design')
    await useCompose().respond('reply', undefined, 'Agreed.')
    expect(useCompose().draft!.body).toBe('Agreed.\n\nSam Okafor\nOkafor Design')
  })
})
