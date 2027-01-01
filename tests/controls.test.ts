import { mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { h } from 'vue'
import CategoryMenu from '@/components/mail/CategoryMenu.vue'
import TimeMenu from '@/components/mail/TimeMenu.vue'
import Menu from '@/components/ui/Menu.vue'
import MenuItem from '@/components/ui/MenuItem.vue'
import Modal from '@/components/ui/Modal.vue'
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
    expect(bar.querySelector('[aria-label="Next conversation"]')).not.toBeNull()
    // The one label that stays when the others go.
    const kept = [...bar.querySelectorAll('.toolbar-keep')].map((label) => label.textContent)
    expect(kept).toEqual(['Ask AI'])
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

describe('toolbar under a finger', () => {
  it('keeps stepping and Favourite within reach in the More menu', async () => {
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
    vi.stubGlobal('matchMedia', (query: string) => ({
      matches: query === '(pointer: coarse)',
      addEventListener() {},
      removeEventListener() {},
    }))
    await start()
    await press('j')
    const bar = region('Conversation actions')
    resize(366)
    await settle()
    expect(bar.querySelector('[aria-label="Next conversation"]')).toBeNull()
    const pick = async (name: RegExp) => {
      await click('More actions')
      await click(name, document.querySelector('[role=menu]')!)
    }
    const before = useMail().openIndex
    await pick(/^Next conversation/)
    expect(useMail().openIndex).toBe(before + 1)
    await pick(/^Previous conversation/)
    expect(useMail().openIndex).toBe(before)
    const favourite = () => useMail().detail!.summary.favourite
    const was = favourite()
    await pick(/Favourite/)
    expect(favourite()).toBe(!was)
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

describe('high contrast', () => {
  it('gives every filled button an edge, as its fill goes there', async () => {
    await start()
    const filled = [...document.querySelectorAll('button')].filter((b) =>
      b.classList.contains('bg-accent'),
    )
    expect(filled).toContain(control('New message').element)
    for (const button of filled) expect(button.className).toContain('forced-colors:border')
  })
})

describe('a dialog', () => {
  const ways = async (app: ReturnType<typeof mount>) => {
    await app.get('dialog').trigger('cancel')
    await app.get('dialog').trigger('click')
    await app.get('[aria-label=Close]').trigger('click')
    return app.emitted('close')?.length ?? 0
  }
  const open = (busy: boolean) =>
    mount(Modal, {
      props: { title: 'Remove?', busy },
      slots: { default: () => h('button', 'Remove') },
      global: { plugins: [createPinia()] },
      attachTo: document.body,
    })

  it('stays while its work goes on, and can be closed again after that', async () => {
    const app = open(true)
    // Chromium can close a dialog although `cancel` was prevented. This keeps it from that.
    expect(app.get('dialog').attributes('closedby')).toBe('none')
    expect(app.get('[aria-label=Close]').attributes('disabled')).toBeDefined()
    expect(await ways(app)).toBe(0)
    await app.setProps({ busy: false })
    expect(app.get('dialog').attributes('closedby')).toBeUndefined()
    expect(await ways(app)).toBe(3)
  })
  it('takes the focus back when its work ends and it is still there', async () => {
    const app = open(false)
    const button = app.get<HTMLButtonElement>('dialog > div > button').element
    button.focus()
    await app.setProps({ busy: true })
    // As a browser does with a button that takes no input any more.
    button.blur()
    await app.setProps({ busy: false })
    expect(document.activeElement).toBe(button)
  })
  it('leaves the focus where the person has put it meanwhile', async () => {
    const app = open(false)
    app.get<HTMLButtonElement>('dialog > div > button').element.focus()
    await app.setProps({ busy: true })
    const field = document.body.appendChild(document.createElement('input'))
    field.focus()
    await app.setProps({ busy: false })
    expect(document.activeElement).toBe(field)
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

describe('a menu at a point', () => {
  const WIDTH = 232
  const active = () => document.activeElement as HTMLElement
  const panel = (label = 'Row') =>
    document.querySelector<HTMLElement>(`body > [aria-label="${label}"]`)
  const items = (label?: string) => [
    ...panel(label)!.querySelectorAll<HTMLElement>('[role^=menuitem]'),
  ]
  const key = async (name: string, init: KeyboardEventInit = {}) => {
    active().dispatchEvent(
      new KeyboardEvent('keydown', { key: name, bubbles: true, cancelable: true, ...init }),
    )
    await settle()
  }
  /** jsdom has no layout, so the window and the content of the menu get a size here. */
  function size(width: number, height: number, content: number) {
    vi.stubGlobal('innerWidth', width)
    vi.stubGlobal('innerHeight', height)
    vi.spyOn(Element.prototype, 'scrollHeight', 'get').mockReturnValue(content)
  }
  beforeEach(() => void setActivePinia(createPinia()))
  afterEach(() => {
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  })

  /** Stands for the row that the menu is for, and has the focus before it opens. */
  function button(name: string) {
    const made = document.body.appendChild(document.createElement('button'))
    made.textContent = name
    return made
  }
  function origin(x = 100, y = 100) {
    const row = button('The row')
    row.focus()
    return { row, from: { x, y, focus: vi.fn(() => row.focus()) } }
  }
  const choices = () => ['One', 'Two'].map((name) => h(MenuItem, () => name))
  async function openAt(x?: number, y?: number, footer = false) {
    const { row, from } = origin(x, y)
    const menu = mount(Menu, {
      props: { label: 'Row', open: true, from },
      slots: { default: choices, ...(footer && { footer: () => h('input') }) },
      attachTo: document.body,
    })
    await settle()
    expect(panel()!.contains(active())).toBe(true)
    return { menu, row, from }
  }

  // The content is 300px high, and the border adds 2px.
  it.each([
    ['at the point', 100, 100, 100, 100],
    ['at the point when it just fits', 1000 - 8 - WIDTH, 800 - 8 - 302, 760, 490],
    ['to the left at the right edge', 761, 100, 761 - WIDTH, 100],
    ['above at the bottom edge', 100, 491, 100, 491 - 302],
    ['to the left and above in the corner', 999, 799, 760, 490],
    ['inside for a point above and left of the window', -50, -50, 8, 8],
    ['inside for a point below and right of the window', 3000, 3000, 760, 490],
  ])('opens %s', async (_, x, y, left, top) => {
    size(1000, 800, 300)
    await openAt(x, y)
    const { style } = panel()!
    expect([style.left, style.top]).toEqual([`${left}px`, `${top}px`])
  })
  it('stays inside the window where it fits on neither side of the point', async () => {
    size(400, 500, 300)
    await openAt(200, 250)
    expect([panel()!.style.left, panel()!.style.top]).toEqual(['8px', '8px'])
  })
  it('scrolls when it is higher than the window', async () => {
    size(1000, 800, 2000)
    await openAt(100, 700)
    expect([panel()!.style.top, panel()!.style.maxHeight]).toEqual(['8px', '784px'])
  })
  it('moves when it is asked for at another point while it is open', async () => {
    size(1000, 800, 300)
    const { menu, from } = await openAt()
    await key('ArrowDown')
    await menu.setProps({ from: { ...from, x: 300, y: 200 } })
    await settle()
    expect([panel()!.style.left, panel()!.style.top]).toEqual(['300px', '200px'])
    expect(active()).toBe(items()[0])
    expect(from.focus).not.toHaveBeenCalled()
  })

  const ways: [string, () => unknown][] = [
    ['Escape', () => key('Escape')],
    ['Tab', () => key('Tab')],
    ['choosing an item', () => items()[1]!.click()],
    [
      'pressing elsewhere',
      () => document.body.dispatchEvent(new Event('pointerdown', { bubbles: true })),
    ],
    // Scrolling does not bubble, so this also shows that it is heard on its way down.
    ['scrolling something else', () => document.body.dispatchEvent(new Event('scroll'))],
    ['resizing the window', () => dispatchEvent(new Event('resize'))],
    ['leaving the window', () => dispatchEvent(new Event('blur'))],
  ]
  it.each(ways)('closes by %s, and gives the focus back once', async (_, close) => {
    const { row, from } = await openAt()
    await close()
    await settle()
    expect(panel()).toBeNull()
    expect(active()).toBe(row)
    expect(from.focus).toHaveBeenCalledTimes(1)
  })
  it('gives the focus back when it is closed from outside or taken away', async () => {
    const first = await openAt()
    await first.menu.setProps({ open: false })
    await settle()
    expect(active()).toBe(first.row)
    const second = await openAt()
    second.menu.unmount()
    await settle()
    expect(active()).toBe(second.row)
  })
  it('leaves the focus alone where it has already moved on', async () => {
    for (const close of ['blur', 'resize']) {
      const { menu, from } = await openAt()
      const frame = document.body.appendChild(document.createElement('iframe'))
      frame.focus()
      dispatchEvent(new Event(close))
      await settle()
      expect(panel()).toBeNull()
      expect(active()).toBe(frame)
      expect(from.focus).not.toHaveBeenCalled()
      menu.unmount()
    }
  })
  it('stays open while its own content scrolls', async () => {
    await openAt()
    panel()!.dispatchEvent(new Event('scroll'))
    items()[0]!.dispatchEvent(new Event('scroll'))
    await settle()
    expect(panel()).not.toBeNull()
  })
  it('lets Tab reach its form before it closes', async () => {
    const { row } = await openAt(100, 100, true)
    await key('Tab')
    expect(active().tagName).toBe('INPUT')
    await key('Tab')
    expect(panel()).toBeNull()
    expect(active()).toBe(row)
  })

  /**
   * In a browser, what an item does can be drawn before the same click reaches
   * the menu around it. jsdom hands the click on at once, so it is sent late here.
   */
  it('does nothing more when the click that closed it arrives late', async () => {
    const { menu, from } = await openAt()
    const [item] = items()
    await menu.setProps({ open: false })
    const next = mount(Menu, {
      props: { label: 'Next', open: true, from },
      slots: { default: choices },
      attachTo: document.body,
    })
    await settle()
    expect(active()).toBe(items('Next')[0])
    item!.click()
    await settle()
    expect(active()).toBe(items('Next')[0])
    expect(from.focus).toHaveBeenCalledTimes(1)
    next.unmount()

    // The same menu can be the one that is open again.
    await menu.setProps({ open: true })
    await settle()
    item!.click()
    await settle()
    expect(panel()!.contains(active())).toBe(true)
  })
  it('hears nothing once it has closed, even when that was at once', async () => {
    const heard = vi.spyOn(document, 'addEventListener')
    const { from } = origin()
    const menu = mount(Menu, { props: { label: 'Row', from }, slots: { default: choices } })
    await menu.setProps({ open: true })
    void menu.setProps({ open: false })
    await settle()
    expect(panel()).toBeNull()
    expect(heard.mock.calls.filter(([type]) => type === 'scroll')).toHaveLength(0)
  })

  it('keeps the system menu away from every menu, and tells nothing below', async () => {
    const heard = vi.fn()
    document.body.addEventListener('contextmenu', heard)
    const ask = () => {
      const event = new MouseEvent('contextmenu', { bubbles: true, cancelable: true })
      active().dispatchEvent(event)
      return event.defaultPrevented
    }
    const { menu } = await openAt()
    expect(ask()).toBe(true)
    menu.unmount()
    await start()
    await click(/All accounts/)
    expect(active().getAttribute('role')).toMatch(/^menuitem/)
    expect(ask()).toBe(true)
    expect(heard).not.toHaveBeenCalled()
    document.body.removeEventListener('contextmenu', heard)
  })
  it('leaves the menus on buttons as they are', async () => {
    size(1000, 800, 300)
    await start()
    await click(/All accounts/)
    const opener = control(/All accounts/).element
    const menu = () => document.querySelector<HTMLElement>('body > [role=menu]')
    const box = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect')
    box.mockReturnValue({ left: 40, right: 140, top: 50, bottom: 80 } as DOMRect)
    dispatchEvent(new Event('resize'))
    document.body.dispatchEvent(new Event('scroll'))
    dispatchEvent(new Event('blur'))
    await settle()
    expect([menu()!.style.left, menu()!.style.top]).toEqual(['40px', '86px'])
    await key('Escape')
    expect(menu()).toBeNull()
    expect(active()).toBe(opener)
  })

  it('offers times there, and gives the focus back after a chosen date', async () => {
    size(1000, 800, 300)
    const warned = vi.spyOn(console, 'warn')
    const { row, from } = origin(990, 100)
    const times = mount(TimeMenu, {
      props: { label: 'Snooze until', note: '', action: 'Snooze', open: true, from },
      attachTo: document.body,
    })
    await settle()
    expect(panel('Snooze until')!.style.left).toBe(`${990 - 272}px`)
    const field = control('Choose a date and time')
    ;(field.element as HTMLElement).focus()
    await field.setValue('2099-01-01T09:00')
    field.element.closest('form')!.dispatchEvent(new Event('submit', { cancelable: true }))
    await settle()
    expect(times.emitted('pick')).toHaveLength(1)
    expect(panel('Snooze until')).toBeNull()
    expect(active()).toBe(row)
    // A gap in the layout around it would count even an empty box.
    expect(times.element.className).toMatch(/\bhidden\b/)
    expect(warned).not.toHaveBeenCalled()
  })
  it('offers categories there, for the conversations it was given', async () => {
    size(1000, 800, 300)
    await start()
    const mail = useMail()
    const warned = vi.spyOn(console, 'warn')
    const [open, ...others] = mail.threads.slice(0, 3).map((t) => t.id)
    await mail.open(open!)
    const before = mail.threads.find((t) => t.id === open)!.categoryId
    const { row, from } = origin(120, 130)
    const menu = mount(CategoryMenu, {
      props: { current: null, bulk: true, of: others, open: true, from },
      attachTo: document.body,
    })
    await settle()
    expect([panel('Category')!.style.left, panel('Category')!.style.top]).toEqual([
      '120px',
      '130px',
    ])
    await click('Travel', panel('Category')!)
    const travel = mail.categories.find((c) => c.name === 'Travel')!.id
    const now = (id: number) => mail.threads.find((t) => t.id === id)!.categoryId
    expect(others.map(now)).toEqual([travel, travel])
    expect(now(open!)).toBe(before)
    expect(active()).toBe(row)
    expect(menu.element.className).toMatch(/\bhidden\b/)
    expect(warned).not.toHaveBeenCalled()
  })
})
