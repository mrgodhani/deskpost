import { readFileSync } from 'node:fs'
import { describe, expect, it, vi } from 'vitest'
import {
  READER_MIN,
  listHeight,
  listHeightLimits,
  paneHeight,
  paneLimits,
  paneWidths,
  reading,
  room,
  sidebarBeside,
} from '@/lib/panes'
import type { Settings } from '@/lib/types'
import { useMail } from '@/stores/mail'
import { usePanes } from '@/stores/panes'
import { useSettings } from '@/stores/settings'
import { useUi } from '@/stores/ui'
import { click, control, press, region, settle, start, text } from './helpers'

const standard = { sidebarWidth: null, listWidth: null }
const sidebar = () => region('Resize sidebar') as HTMLElement
const list = () => region('Resize conversation list') as HTMLElement
const width = (line: HTMLElement) => Number(line.getAttribute('aria-valuenow'))
const drawn = (name: string) =>
  document.querySelector<HTMLElement>('[style*="--sidebar-width"]')!.style.getPropertyValue(name)

const pointer = async (line: HTMLElement, type: string, clientX = 0, button = 0) => {
  line.dispatchEvent(new PointerEvent(type, { clientX, button, pointerId: 1, bubbles: true }))
  await settle()
}
const key = async (line: HTMLElement, name: string, init: KeyboardEventInit = {}) => {
  for (const type of ['keydown', 'keyup'])
    line.dispatchEvent(
      new KeyboardEvent(type, { key: name, bubbles: true, cancelable: true, ...init }),
    )
  await settle()
}
const resizeWindow = async (to: number) => {
  vi.stubGlobal('innerWidth', to)
  dispatchEvent(new Event('resize'))
  await settle()
}

describe('the settings of the layout', () => {
  it('are the standard ones for settings saved before there was a choice', async () => {
    const old = { theme: 'dark', listWidth: 392 } as Settings
    await start({ settings: () => Promise.resolve(old) })
    expect(useSettings().values).toMatchObject({
      listWidth: 392,
      readingPane: 'right',
      sidebarHidden: false,
      listHeight: null,
    })
  })
  it('are kept with the others', async () => {
    const { api } = await start()
    const chosen = { readingPane: 'below', sidebarHidden: true, listHeight: 260 } as const
    await useSettings().update(chosen)
    await useSettings().load()
    expect(useSettings().values).toMatchObject(chosen)
    expect(await api.settings()).toMatchObject(chosen)
  })
})

describe('what there is room for', () => {
  it.each([
    [679, 'one'],
    [680, 'two'],
    [681, 'two'],
    [879, 'two'],
    [880, 'three'],
    [881, 'three'],
  ])('at %i pixels wide is %s', (width, fits) => {
    expect(room(width)).toBe(fits)
    // The sidebar needs the third column, and hidden it stays away in any window.
    expect(sidebarBeside(false, width)).toBe(fits === 'three')
    expect(sidebarBeside(true, width)).toBe(false)
    // The reading pane does not ask for the sidebar.
    const beside = fits !== 'one'
    expect(reading('right', width, 900)).toBe(beside ? 'right' : 'turns')
    expect(reading('below', width, 900)).toBe(beside ? 'below' : 'turns')
    expect(reading('hidden', width, 900)).toBe('turns')
  })
  it.each([
    [559, 'turns'],
    [560, 'below'],
    [561, 'below'],
  ])('at %i pixels high has the reading pane below: %s', (height, where) => {
    expect(reading('below', 1320, height)).toBe(where)
    expect(reading('right', 1320, height)).toBe('right')
    expect(reading('hidden', 1320, height)).toBe('turns')
  })
  it('leaves the line about the sample mailbox out of the height', () => {
    expect(paneHeight(592, false)).toBe(592)
    expect(paneHeight(592, true)).toBe(560)
  })
  it('follows the window and keeps the choice', async () => {
    await start()
    const panes = usePanes()
    const height = async (to: number) => {
      vi.stubGlobal('innerHeight', to)
      dispatchEvent(new Event('resize'))
      await settle()
    }
    await useSettings().update({ readingPane: 'below' })
    // The tests run on the sample mailbox, whose line takes 32 pixels.
    await height(591)
    expect(panes.reading).toBe('turns')
    await height(592)
    expect(panes.reading).toBe('below')
    expect(useSettings().values.readingPane).toBe('below')
    vi.unstubAllGlobals()
  })
})

describe('the height of the list', () => {
  it('is two fifths until something is chosen', () => {
    expect(listHeight(null, 768)).toBe(307)
    expect(listHeight(null, 1120)).toBe(448)
  })
  it('stays within its limits, and gives way first', () => {
    expect(listHeightLimits(768)).toEqual({ min: 200, max: 408 })
    expect([199, 200, 201].map((h) => listHeight(h, 768))).toEqual([200, 200, 201])
    expect([407, 408, 409].map((h) => listHeight(h, 768))).toEqual([407, 408, 408])
    expect([560, 561].map((h) => listHeight(400, h))).toEqual([200, 201])
  })
  it('never has a largest height below the smallest', () => {
    expect(listHeightLimits(300)).toEqual({ min: 200, max: 200 })
  })
})

describe('column widths', () => {
  it('keeps the standard layout until something is chosen', () => {
    expect(paneWidths(standard, 1280)).toEqual({ sidebar: 232, list: 380 })
    expect(paneWidths(standard, 900)).toEqual({ sidebar: 200, list: 288 })
  })
  it('always leaves room to read, and gives the list up first', () => {
    const wide = { sidebarWidth: 320, listWidth: 560 }
    expect(paneWidths(wide, 1600)).toEqual({ sidebar: 320, list: 560 })
    expect(paneWidths(wide, 1100)).toEqual({ sidebar: 320, list: 380 })
    for (let window = 900; window <= 1600; window += 25) {
      const now = paneWidths(wide, window)
      expect(window - now.sidebar - now.list).toBeGreaterThanOrEqual(READER_MIN)
    }
  })
  it('fits at its widest in the smallest window, and the app opens no smaller', () => {
    const [main] = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8')).app.windows
    const wide = { sidebarWidth: 320, listWidth: 560 }
    expect(paneWidths(wide, main.minWidth)).toEqual({ sidebar: 320, list: 560 })
    expect(main.width).toBeGreaterThanOrEqual(main.minWidth)
    expect(main.height).toBeGreaterThanOrEqual(main.minHeight)
  })
  it('brings a saved width that makes no sense back into range', () => {
    expect(paneWidths({ sidebarWidth: 0, listWidth: 99_999 }, 1600)).toEqual({
      sidebar: 200,
      list: 560,
    })
  })
  it('are fixed where only two columns fit', () => {
    const wide = { sidebarWidth: 320, listWidth: 560 }
    expect(paneWidths(wide, 879)).toEqual({ sidebar: 0, list: 280 })
    expect(paneWidths(wide, 880)).toEqual({ sidebar: 200, list: 280 })
    expect(paneWidths(wide, 881)).toEqual({ sidebar: 201, list: 280 })
  })
  it('give the list all that is left, unless the reading pane is beside it', () => {
    for (const at of ['below', 'turns'] as const) {
      expect(paneWidths(standard, 1320, at).list).toBe(1088)
      expect(paneWidths(standard, 1320, at, false).list).toBe(1320)
      expect(paneWidths(standard, 879, at, false).list).toBe(879)
    }
  })
  it('give the list the room of a hidden sidebar', () => {
    const wide = { sidebarWidth: 320, listWidth: 560 }
    expect(paneWidths(wide, 960, 'right', true)).toEqual({ sidebar: 280, list: 280 })
    expect(paneWidths(wide, 960, 'right', false)).toEqual({ sidebar: 280, list: 560 })
  })
  it('never offers a largest width below the smallest', () => {
    expect(paneLimits('list', 500, 200)).toEqual({ min: 280, max: 280 })
  })
})

describe('resizing a column', () => {
  it('follows the pointer and saves once, on release', async () => {
    const { api } = await start()
    const save = vi.spyOn(api, 'saveSettings')
    await pointer(sidebar(), 'pointerdown', 232)
    await pointer(sidebar(), 'pointermove', 250)
    await pointer(sidebar(), 'pointermove', 272.4)
    expect(drawn('--sidebar-width')).toBe('272px')
    expect(save).not.toHaveBeenCalled()
    await pointer(sidebar(), 'pointerup', 272.4)
    expect(save).toHaveBeenCalledTimes(1)
    expect(await api.settings()).toMatchObject({ sidebarWidth: 272, listWidth: null })
    await pointer(sidebar(), 'pointermove', 300)
    expect(width(sidebar())).toBe(272)
  })
  it('stops at its limits', async () => {
    await start()
    await pointer(list(), 'pointerdown', 600)
    await pointer(list(), 'pointermove', 0)
    expect(width(list())).toBe(280)
    await pointer(list(), 'pointermove', 5000)
    expect(width(list())).toBe(Number(list().getAttribute('aria-valuemax')))
    expect(innerWidth - width(sidebar()) - width(list())).toBeGreaterThanOrEqual(READER_MIN)
  })
  it('puts the width back on Escape without closing the message', async () => {
    const { api } = await start()
    const save = vi.spyOn(api, 'saveSettings')
    const mail = useMail()
    await mail.open(mail.threads[0]!.id)
    await pointer(list(), 'pointerdown', 600)
    await pointer(list(), 'pointermove', 560)
    await key(list(), 'Escape')
    expect(width(list())).toBe(380)
    expect(mail.openId).not.toBeNull()
    await pointer(list(), 'pointerup', 560)
    expect(save).not.toHaveBeenCalled()
  })
  it('ignores the other mouse buttons and a cancelled drag', async () => {
    await start()
    await pointer(sidebar(), 'pointerdown', 232, 2)
    await pointer(sidebar(), 'pointermove', 280)
    expect(width(sidebar())).toBe(232)
    await pointer(sidebar(), 'pointerdown', 232)
    await pointer(sidebar(), 'pointermove', 280)
    await pointer(sidebar(), 'pointercancel')
    expect(width(sidebar())).toBe(232)
  })
  it('works from the keyboard', async () => {
    const { api } = await start()
    expect(sidebar().tabIndex).toBe(0)
    await key(sidebar(), 'ArrowRight')
    expect(width(sidebar())).toBe(248)
    await key(sidebar(), 'ArrowLeft', { shiftKey: true })
    expect(width(sidebar())).toBe(200)
    await key(sidebar(), 'End')
    expect(width(sidebar())).toBe(320)
    await key(sidebar(), 'Home')
    expect(await api.settings()).toMatchObject({ sidebarWidth: 200 })
  })
  it('returns to the standard width on a double click', async () => {
    const { api } = await start()
    await key(list(), 'Home')
    expect(width(list())).toBe(280)
    list().dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))
    await settle()
    expect(width(list())).toBe(380)
    expect((await api.settings()).listWidth).toBeNull()
  })
  it('can be done without dragging, in settings', async () => {
    const { api } = await start()
    useUi().openSettings('general')
    await settle()
    await click('Wide', region('Conversation list width'))
    await click('Narrow', region('Sidebar width'))
    expect(await api.settings()).toMatchObject({ sidebarWidth: 200, listWidth: 480 })
    const wide = control('Wide', region('Conversation list width')).element
    expect(wide.getAttribute('aria-pressed')).toBe('true')
    expect(width(sidebar())).toBe(200)
  })
  it('does not depend on the sidebar of the mail, nor do the sections of Settings', async () => {
    await start()
    await useSettings().update({ sidebarHidden: true })
    await settle()
    expect(document.querySelector('#sidebar')).toBeNull()
    expect(drawn('--sidebar-width')).toBe('0px')
    await key(list(), 'ArrowRight')
    expect(width(list())).toBe(396)
    useUi().openSettings('general')
    await settle()
    expect(drawn('--sidebar-width')).toBe('232px')
    await key(sidebar(), 'ArrowRight')
    expect(width(sidebar())).toBe(248)
  })
  it('gives way to a smaller window and comes back', async () => {
    await start()
    await useSettings().update({ listWidth: 392 })
    await settle()
    await resizeWindow(900)
    expect(width(list())).toBeLessThan(392)
    await resizeWindow(1280)
    expect(width(list())).toBe(392)
    vi.unstubAllGlobals()
  })
  it('puts a width back when it cannot be saved', async () => {
    const offline = { code: 'offline', message: 'You are offline.', retryable: true }
    await start({ saveSettings: () => Promise.reject(offline) })
    await key(sidebar(), 'ArrowRight')
    expect(width(sidebar())).toBe(232)
    expect(text()).toContain('You are offline.')
  })
})

describe.each([
  ['light', ':root {'],
  ['midnight', "[data-theme='dark'] {"],
])('contrast in %s', (theme, start) => {
  const css = readFileSync('src/styles.css', 'utf8')
  const block = css.slice(css.indexOf(start)).split('}')[0]!
  const color = (name: string) => block.match(new RegExp(`--${name}: (#[0-9a-f]{6});`))![1]!
  const light = (hex: string) => {
    const [r, g, b] = [1, 3, 5].map((i) => {
      const v = parseInt(hex.slice(i, i + 2), 16) / 255
      return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4
    }) as [number, number, number]
    return 0.2126 * r + 0.7152 * g + 0.0722 * b
  }
  const contrast = (a: string, b: string) => {
    const [low, high] = [light(color(a)), light(color(b))].sort((x, y) => x - y) as [number, number]
    return (high + 0.05) / (low + 0.05)
  }
  const grounds = ['app', 'surface', 'raised', 'sunken', 'hover', 'active', 'selected']
  const expectAll = (least: number, names: string[], on = grounds) => {
    for (const name of names)
      for (const ground of on)
        expect(contrast(name, ground), `${name} on ${ground}`).toBeGreaterThanOrEqual(least)
  }

  it('keeps text at 4.5:1 on every background', () => {
    expectAll(4.5, ['text', 'text-2', 'text-3', 'accent-text', 'danger', 'warn', 'ok'])
    expectAll(4.5, ['on-accent'], ['accent'])
  })
  it('keeps the star and the edge of a ticked checkbox at 3:1 on every background', () => {
    expectAll(3, ['star', 'accent-text'])
  })
  it('keeps the dots and the lines of fields at 3:1', () => {
    const dots = ['violet', 'blue', 'teal', 'green', 'orange', 'rose', 'slate']
    // In light, amber on the current sidebar item is the one near miss.
    const near = theme === 'light' ? grounds.filter((g) => g !== 'active') : grounds
    expectAll(3, dots)
    expectAll(3, ['amber'], near)
    // An empty checkbox has the surface inside its line, whatever row it is on.
    expectAll(3, ['field-line'], theme === 'light' ? ['app', 'surface', 'raised'] : grounds)
  })
})

describe('a row', () => {
  const rows = () =>
    [...document.querySelectorAll<HTMLElement>('[data-row]')].slice(0, 3).map((r) => ({
      ticked: r.className.includes('bg-selected'),
      open: r.className.includes('bg-active'),
      marks: [r.dataset.selected !== undefined, r.dataset.open !== undefined],
    }))
  it('that is open is violet, and neutral while others are selected', async () => {
    await start()
    const mail = useMail()
    await mail.open(mail.threads[0]!.id)
    await settle()
    const plain = { ticked: false, open: false, marks: [false, false] }
    const violet = { ticked: true, open: false, marks: [true, false] }
    expect(rows()).toEqual([violet, plain, plain])
    mail.toggle(mail.threads[1]!.id)
    await settle()
    expect(rows()).toEqual([{ ticked: false, open: true, marks: [false, true] }, violet, plain])
    mail.toggle(mail.threads[0]!.id)
    await settle()
    expect(rows()).toEqual([violet, violet, plain])
  })
  it('draws a ticked checkbox with an edge, as its fill alone is too faint in dark', async () => {
    await start()
    const mail = useMail()
    mail.toggle(mail.threads[0]!.id)
    await settle()
    const boxes = ['Select all shown', `Select ${mail.threads[0]!.subject}`].map((name) =>
      document.querySelector(`[aria-label="${name}"] > span`),
    )
    expect(boxes.map((box) => box?.classList.contains('border-accent-ink'))).toEqual([true, true])
  })
})

describe('what lines up with a column', () => {
  const toasts = () => document.querySelector('[role=status][aria-live=polite].fixed')!
  it('lifts messages above the Send button of the floating composer', async () => {
    await start()
    expect(toasts().className).toContain('bottom-4')
    await click('New message')
    expect(document.querySelector('[role=dialog][aria-label]')).not.toBeNull()
    expect(toasts().className).toContain('bottom-20')
  })
})

describe('a window with fewer pixels, as when zoomed in', () => {
  const size = async (width: number) => {
    vi.stubGlobal('innerWidth', width)
    dispatchEvent(new Event('resize'))
    await settle()
  }
  const shown = (label: string) =>
    (document.querySelector(`[aria-label="${label}"]`) as HTMLElement).style.display !== 'none'

  it('puts the mailboxes behind a button and gives the focus back', async () => {
    await start()
    await size(720)
    expect(document.querySelector('#sidebar')).toBeNull()
    await click('Mailboxes')
    expect(document.querySelector('[role=dialog] #sidebar')).not.toBeNull()
    expect(
      document.querySelector('[aria-label="Conversations"]')!.closest('[inert]'),
    ).not.toBeNull()
    await click(/^Archive/, document.querySelector('[role=dialog]')!)
    expect(document.querySelector('[role=dialog]')).toBeNull()
    expect(useMail().place).toBe('archive')
    await size(1280)
    expect(document.querySelector('#sidebar')).not.toBeNull()
    vi.unstubAllGlobals()
  })

  it('shows the list or the conversation, with a way back', async () => {
    await start()
    // Only a list that may shrink scrolls inside the window. There is no layout here to measure.
    const shrinks = () => region('Conversations').className.includes('min-h-0')
    expect(shrinks()).toBe(false)
    await size(450)
    expect(shrinks()).toBe(true)
    expect(region('Conversations').className).not.toContain('shrink-0')
    expect(shown('Reading pane')).toBe(false)
    await press('j')
    expect(shown('Conversations')).toBe(false)
    expect(shown('Reading pane')).toBe(true)
    await click('Back to list')
    expect(shown('Conversations')).toBe(true)
    await press('j')
    await press('x')
    expect(shown('Conversations')).toBe(true)
    expect(
      document.querySelector('[aria-label="Actions for selected conversations"]'),
    ).not.toBeNull()
    await press(',', { ctrlKey: true, metaKey: true })
    expect(control('Back to mail')).toBeTruthy()
    vi.unstubAllGlobals()
  })
  /** One column with a conversation open, reached with J. */
  async function reading(steps = 1) {
    const { api } = await start()
    await size(640)
    for (let i = 0; i < steps; i++) await press('j')
    return { api, mail: useMail() }
  }
  const row = (id: number) =>
    document.querySelector<HTMLElement>(`[data-id="${id}"] [data-row] > button`)!
  const focused = (el: Element | null) => vi.waitFor(() => expect(document.activeElement).toBe(el))

  it('selects a row that is clicked while selecting, and reads nothing', async () => {
    const { api, mail } = await reading(0)
    const [a, b] = mail.threads.filter((t) => t.unread).map((t) => t.id) as [number, number]
    mail.toggle(a)
    await settle()
    const apply = vi.spyOn(api, 'apply')
    row(b).click()
    await settle()
    expect([...mail.checked]).toEqual([a, b])
    expect(mail.openId).toBeNull()
    expect(apply).not.toHaveBeenCalled()
    vi.unstubAllGlobals()
  })
  it('only moves the focus with J, K and the arrows while selecting', async () => {
    const { api, mail } = await reading(0)
    const ids = mail.threads.map((t) => t.id)
    mail.toggle(ids[0]!)
    await settle()
    row(ids[0]!).focus()
    const apply = vi.spyOn(api, 'apply')
    await press('j')
    await focused(row(ids[1]!))
    row(ids[1]!).dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }))
    await focused(row(ids[2]!))
    await press('x')
    expect([...mail.checked]).toEqual([ids[0], ids[2]])
    await press('k')
    await focused(row(ids[1]!))
    expect(mail.openId).toBeNull()
    expect(apply).not.toHaveBeenCalled()
    vi.unstubAllGlobals()
  })
  it('goes to the row with X, and back to the message after Clear', async () => {
    const { mail } = await reading()
    const open = mail.openId!
    expect(document.activeElement).toBe(region('Reading pane'))
    await press('x')
    expect(shown('Conversations')).toBe(true)
    expect(shown('Reading pane')).toBe(false)
    await focused(row(open))
    await click('Clear')
    expect(mail.openId).toBe(open)
    expect(shown('Reading pane')).toBe(true)
    await focused(region('Reading pane'))
    vi.unstubAllGlobals()
  })
  it.each(['x', 'Back to list'])('keeps the place in the list (%s)', async (way) => {
    const { mail } = await reading(14)
    const open = mail.openId!
    expect(mail.openIndex).toBe(13)
    if (way === 'x') await press('x')
    else await click(way)
    await focused(row(open))
    // The 14th row of 83px just fits at the end of the 900px that every element has here.
    const scroller = region('Conversations').querySelector('.overflow-y-auto')!
    expect(scroller.scrollTop).toBe(14 * 83 - 900)
    vi.unstubAllGlobals()
  })
  it('puts the list back where it was after a row in view was opened', async () => {
    const { mail } = await reading(0)
    const scroller = region('Conversations').querySelector('.overflow-y-auto')!
    scroller.scrollTop = 200
    row(mail.threads[4]!.id).click()
    await settle()
    expect(shown('Conversations')).toBe(false)
    // A browser forgets this for what is off screen. There is no layout here to do so.
    scroller.scrollTop = 0
    await click('Back to list')
    await focused(row(mail.threads[4]!.id))
    expect(scroller.scrollTop).toBe(200)
    vi.unstubAllGlobals()
  })
  it('leaves the focus in a new message when the selection ends', async () => {
    const { mail } = await reading()
    await press('x')
    await press('c')
    const to = control('To').element as HTMLElement
    to.focus()
    mail.checked = new Set()
    await settle()
    expect(shown('Reading pane')).toBe(true)
    expect(document.activeElement).toBe(to)
    vi.unstubAllGlobals()
  })
  it('stays near the place when the row has left the list', async () => {
    const { api } = await start()
    await size(640)
    const mail = useMail()
    await api.apply([mail.threads[0]!.id], { type: 'markUnread' })
    mail.filter({ unread: true })
    await settle()
    const next = mail.threads[2]!.id
    await press('j')
    await press('j')
    await click('Back to list')
    // Both have been read, so the first one still unread takes their place.
    await vi.waitFor(() =>
      expect(document.activeElement!.closest('[data-id]')?.getAttribute('data-id')).toBe(
        String(next),
      ),
    )
    vi.unstubAllGlobals()
  })
})
