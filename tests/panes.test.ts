import { readFileSync } from 'node:fs'
import { describe, expect, it, onTestFinished, vi } from 'vitest'
import { participants } from '@/lib/format'
import {
  READER_MIN,
  clearOf,
  fits as hasRoom,
  listHeight,
  listHeightLimits,
  paneHeight,
  paneLimits,
  paneWidths,
  reading,
  room,
  rowHeight,
  senderWidth,
  shortReader,
  sidebarBeside,
  wideList,
} from '@/lib/panes'
import type { Settings } from '@/lib/types'
import { useAgents } from '@/stores/agents'
import { useAi } from '@/stores/ai'
import { useCompose } from '@/stores/compose'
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
/** Enter on a row, which a browser turns into a click. */
const enter = async () => {
  ;(document.activeElement as HTMLElement).click()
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
  it('go back to what was saved when two choices in a row cannot be', async () => {
    const fail: (() => void)[] = []
    const { api } = await start({
      saveSettings: () =>
        new Promise((_, reject) => {
          fail.push(() => reject({ code: 'storage', message: 'Disk full.', retryable: true }))
        }),
    })
    const settings = useSettings()
    void settings.update({ readingPane: 'hidden' })
    void settings.update({ sidebarHidden: true })
    expect(settings.values).toMatchObject({ readingPane: 'hidden', sidebarHidden: true })
    await settle()
    fail[0]!()
    await settle()
    // The second one is still being saved, and stays until that fails too.
    expect(settings.values).toMatchObject({ readingPane: 'right', sidebarHidden: true })
    fail[1]!()
    await settle()
    expect(settings.values).toMatchObject({ readingPane: 'right', sidebarHidden: false })
    expect(settings.values).toEqual({ ...settings.values, ...(await api.settings()) })
  })
  it('keep a choice that could be saved, without the one before it that could not', async () => {
    const { api } = await start()
    const settings = useSettings()
    vi.spyOn(api, 'saveSettings').mockRejectedValueOnce({ code: 'storage', message: 'Disk full.' })
    await Promise.all([
      settings.update({ readingPane: 'hidden' }),
      settings.update({ sidebarHidden: true }),
    ])
    const kept = { readingPane: 'right', sidebarHidden: true }
    expect(settings.values).toMatchObject(kept)
    expect(await api.settings()).toMatchObject(kept)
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
    for (const choice of ['right', 'below'] as const)
      expect(hasRoom(choice, width, 900)).toBe(beside)
    expect(hasRoom('hidden', width, 900)).toBe(true)
  })
  it.each([
    [559, 'turns'],
    [560, 'below'],
    [561, 'below'],
  ])('at %i pixels high has the reading pane below: %s', (height, where) => {
    expect(reading('below', 1320, height)).toBe(where)
    expect(reading('right', 1320, height)).toBe('right')
    expect(reading('hidden', 1320, height)).toBe('turns')
    expect(hasRoom('below', 1320, height)).toBe(where === 'below')
    expect(hasRoom('right', 1320, height)).toBe(true)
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

describe('a reply', () => {
  it('takes the whole reading pane when that is low', () => {
    // Below the list the height of the pane counts, and otherwise that of the window.
    expect([479, 480].map((pane) => shortReader('below', 900, pane))).toEqual([true, false])
    for (const at of ['right', 'turns'] as const)
      expect([480, 481].map((window) => shortReader(at, window, window))).toEqual([true, false])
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

describe('a list with one line for each conversation', () => {
  it('starts at 680 pixels', () => {
    expect([679, 680, 681].map(wideList)).toEqual([false, true, true])
  })
  it('has lower rows, and the others stay as they are', () => {
    expect([rowHeight(true, false), rowHeight(true, true)]).toEqual([44, 36])
    expect([rowHeight(false, false), rowHeight(false, true)]).toEqual([83, 56])
  })
  it('gives the sender a share of the width, within limits', () => {
    expect([680, 900, 1088, 1320].map(senderWidth)).toEqual([150, 198, 239, 240])
  })

  const pane = () => region('Conversations') as HTMLElement
  const items = () => [...pane().querySelectorAll('li')]
  const scroller = () => pane().querySelector('.overflow-y-auto')!
  const chosen = async (values: Partial<Settings>) => {
    await useSettings().update(values)
    await settle()
  }
  const heights = () => [...new Set(items().map((li) => li.style.height))]

  it('goes by the width of the list, not by the layout', async () => {
    await start()
    onTestFinished(() => void vi.unstubAllGlobals())
    expect(heights()).toEqual(['83px'])
    await chosen({ readingPane: 'hidden' })
    expect(heights()).toEqual(['44px'])
    await resizeWindow(679)
    expect(heights()).toEqual(['83px'])
    await resizeWindow(680)
    expect(heights()).toEqual(['44px'])
    // Beside the widest sidebar that fits, the list is just as wide as it has to be.
    await resizeWindow(880)
    await chosen({ sidebarWidth: 320 })
    expect(usePanes().widths.list).toBe(680)
    expect(heights()).toEqual(['44px'])
  })
  it('says the same to a screen reader, and shows the preview only with room for it', async () => {
    await start()
    const names = () =>
      items().map((li) => [...li.querySelectorAll('button')].map((b) => b.ariaLabel))
    const before = names()
    await chosen({ readingPane: 'below' })
    expect(names()).toEqual(before)
    expect(pane().textContent).toContain('Two edits are left')
    expect(pane().textContent).toContain('Clients')
    await chosen({ density: 'compact' })
    expect(heights()).toEqual(['36px'])
    expect(names()).toEqual(before)
    expect(pane().textContent).not.toContain('Two edits are left')
    expect(pane().textContent).toContain('Clients')
  })
  it('has the controls of the header in the order they are seen', async () => {
    await start()
    const order = () =>
      [...pane().querySelectorAll('header input, header button')].map(
        (el) => el.getAttribute('aria-label') ?? el.textContent!.trim(),
      )
    const search = control('Search mail').element
    expect(order()).toEqual(['All', 'Unread', 'View', 'Search mail'])
    await chosen({ readingPane: 'below' })
    expect(order()).toEqual(['Search mail', 'All', 'Unread', 'View'])
    expect(control('Search mail').element).toBe(search)
  })
  it.each(['Search mail', 'Unread', 'View'])('leaves the focus on "%s"', async (name) => {
    await start()
    for (const readingPane of ['below', 'right', 'hidden'] as const) {
      ;(control(name).element as HTMLElement).focus()
      await chosen({ readingPane })
      expect(document.activeElement).toBe(control(name).element)
    }
  })
  it('keeps the first row in view when rows change their height', async () => {
    await start()
    onTestFinished(() => void vi.unstubAllGlobals())
    // A quarter of the fifth row is out of view.
    scroller().scrollTop = 4.25 * 83
    await chosen({ readingPane: 'hidden' })
    expect(scroller().scrollTop).toBe(4.25 * 44)
    await chosen({ density: 'compact' })
    expect(scroller().scrollTop).toBe(4.25 * 36)
    await resizeWindow(640)
    expect(scroller().scrollTop).toBe(4.25 * 56)
  })
  it('does so too while a conversation covers the list', async () => {
    await start()
    onTestFinished(() => void vi.unstubAllGlobals())
    const mail = useMail()
    await chosen({ readingPane: 'hidden' })
    scroller().scrollTop = 4.25 * 44
    await mail.open(mail.threads[6]!.id)
    await settle()
    expect(pane().style.display).toBe('none')
    // A browser forgets this for what is off screen.
    scroller().scrollTop = 0
    await resizeWindow(640)
    await click('Back to list')
    expect(scroller().scrollTop).toBe(Math.round(4.25 * 83))
    await vi.waitFor(() => expect(document.activeElement!.closest('li')).toBe(items()[6]))
  })
  it('keeps the row with the focus when zooming in makes the rows higher and the list lower', async () => {
    await start()
    onTestFinished(() => void vi.unstubAllGlobals())
    await chosen({ readingPane: 'hidden' })
    // A browser has the new height at once, before anything is drawn again.
    Object.defineProperty(scroller(), 'clientHeight', {
      get: () => (innerWidth < 680 ? 255 : 688),
    })
    const row = items()[12]!.querySelector<HTMLElement>('[data-row] > button')!
    row.focus()
    await resizeWindow(660)
    expect(document.activeElement).toBe(row)
    expect(scroller().scrollTop).toBe(13 * 83 - 255)
  })
  it('has the whole title at hand where there is no room for it', async () => {
    await start()
    useMail().filter({ search: 'a' })
    await settle()
    expect(pane().querySelector('h1')!.title).toBe('Search results')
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

it('changes sizes at once with reduced motion', () => {
  // Any duration on every element is a transition of every property. The list then has no height
  // for a frame, and lets go of its rows and the focus. There is no layout here to show that.
  const css = readFileSync('src/styles.css', 'utf8')
  const block = css.slice(css.indexOf('@media (prefers-reduced-motion: reduce)')).split('}')[0]!
  expect(block).toContain('transition-duration: 0s !important;')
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
    expect(shown('Conversations')).toBe(true)
    await enter()
    expect(shown('Conversations')).toBe(false)
    expect(shown('Reading pane')).toBe(true)
    await click('Back to list')
    expect(shown('Conversations')).toBe(true)
    await press('j')
    await enter()
    await press('x')
    expect(shown('Conversations')).toBe(true)
    expect(
      document.querySelector('[aria-label="Actions for selected conversations"]'),
    ).not.toBeNull()
    await press(',', { ctrlKey: true, metaKey: true })
    expect(control('Back to mail')).toBeTruthy()
    vi.unstubAllGlobals()
  })
  /** One column with a conversation open. J goes to its row, and Enter opens it. */
  async function reading(steps = 1) {
    const { api } = await start()
    await size(640)
    for (let i = 0; i < steps; i++) await press('j')
    if (steps) await enter()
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
    await enter()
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

describe('the Mailboxes button', () => {
  const failed = { accountId: '', phase: 'error', lastSuccess: null, message: 'Refused' } as const
  /** Without the sidebar beside the mail. */
  async function behind(
    replace: Parameters<typeof start>[0] = {},
    options: Parameters<typeof start>[1] = {},
  ) {
    const { api } = await start(replace, options)
    await useSettings().update({ sidebarHidden: true })
    await settle()
    return { api, mail: useMail() }
  }
  const button = () => control(/^Mailboxes/).element
  const name = () => button().getAttribute('aria-label')
  /** The icon, and a mark while something waits. */
  const icons = () => button().querySelectorAll('svg').length

  it('says nothing more while nothing waits', async () => {
    const { mail } = await behind()
    expect([name(), icons()]).toEqual(['Mailboxes', 1])
    mail.setSync({ ...failed, accountId: mail.accounts[0]!.id, phase: 'offline' })
    await settle()
    expect([name(), icons()]).toEqual(['Mailboxes', 1])
  })
  it('says that an account has a sync problem, as the sidebar does', async () => {
    const { mail } = await behind()
    const [first, second] = mail.accounts.map((a) => a.id) as [string, string]
    mail.setSync({ ...failed, accountId: first })
    await settle()
    expect([name(), icons()]).toEqual(['Mailboxes, sync problem', 2])
    expect(button().getAttribute('data-tip')).toBe('Mailboxes, sync problem')
    // The sidebar speaks only of the account that is shown.
    mail.go('inbox', { account: second })
    await settle()
    expect([name(), icons()]).toEqual(['Mailboxes', 1])
  })
  it.each([
    ['ready', 'update ready'],
    ['deb', 'update available'],
    ['waiting', 'restart waiting'],
  ] as const)('says what can be done about an update (%s)', async (update, words) => {
    await behind({}, { update })
    expect([name(), icons()]).toEqual([`Mailboxes, ${words}`, 2])
  })
  it('says that agents did something, or are stopped, beside what else waits', async () => {
    const { mail } = await behind({}, { agent: 'inUse', update: 'ready' })
    expect(name()).toBe('Mailboxes, update ready, what agents did')
    useAgents().state = { ...useAgents().state!, waitForReview: true }
    mail.setSync({ ...failed, accountId: mail.accounts[0]!.id })
    await settle()
    expect(name()).toBe('Mailboxes, sync problem, update ready, agents stopped')
    expect(icons()).toBe(2)
  })
})

describe('the place of a message at the bottom', () => {
  const button = (from: number) => ({ from, to: from + 32 })
  it('is the usual one while it covers nothing', () => {
    expect(clearOf([], 16, 44, 768)).toBe(16)
    expect(clearOf([button(300)], 16, 44, 768)).toBe(16)
  })
  it('is above the buttons, or between them when it fits there', () => {
    expect(clearOf([button(40)], 16, 44, 768)).toBe(80)
    // From 80 to 124 it is clear of the second row by 8 pixels, and one pixel less is too near.
    expect(clearOf([button(132), button(40)], 16, 44, 768)).toBe(80)
    expect(clearOf([button(131), button(40)], 16, 44, 768)).toBe(171)
  })
  it('is none where the window has no room for it', () => {
    expect(clearOf([button(40)], 16, 44, 132)).toBe(80)
    expect(clearOf([button(40)], 16, 44, 131)).toBeNull()
  })
})

describe('without a reading pane', () => {
  const pane = (label: string) => region(label) as HTMLElement
  const shown = (label: string) => pane(label).style.display !== 'none'
  const row = (id: number) =>
    document.querySelector<HTMLElement>(`[data-id="${id}"] [data-row] > button`)!
  const scroller = () => pane('Conversations').querySelector('.overflow-y-auto')!
  const active = () => document.activeElement as HTMLElement
  const focused = (el: Element | null) => vi.waitFor(() => expect(active()).toBe(el))
  const HIDE = 'Hide the reading pane'
  const RIGHT = 'Reading pane on the right'
  /** From what has the focus, as a browser sends it, so that a field could keep it. */
  const palette = async () => {
    active().dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'k',
        ctrlKey: true,
        metaKey: true,
        bubbles: true,
        cancelable: true,
      }),
    )
    await settle()
  }
  const offered = () =>
    [...document.querySelectorAll('#palette-list [role=option]')].map((o) => o.textContent)
  async function choose(name: string) {
    await palette()
    await click(name)
  }
  async function hidden(replace: Parameters<typeof start>[0] = {}) {
    const { api } = await start(replace)
    await choose(HIDE)
    const mail = useMail()
    return { api, mail, ids: mail.threads.map((t) => t.id) }
  }
  const arrow = async (name: string) => {
    active().dispatchEvent(
      new KeyboardEvent('keydown', { key: name, bubbles: true, cancelable: true }),
    )
    await settle()
  }

  it('is chosen in the palette, kept, and undone there', async () => {
    const { api } = await hidden()
    expect(shown('Reading pane')).toBe(false)
    expect(document.querySelector('#sidebar')).not.toBeNull()
    expect(document.querySelector('[aria-label="Resize conversation list"]')).toBeNull()
    expect((await api.settings()).readingPane).toBe('hidden')
    await palette()
    expect(offered()).toContain(RIGHT)
    expect(offered()).not.toContain(HIDE)
    await click(RIGHT)
    expect(shown('Reading pane')).toBe(true)
    expect((await api.settings()).readingPane).toBe('right')
    await palette()
    expect(offered()).toContain(HIDE)
    expect(offered()).not.toContain(RIGHT)
  })
  it('offers what is not chosen, also when the window has no room for the choice', async () => {
    await start()
    await resizeWindow(640)
    await palette()
    expect(offered()).toContain(HIDE)
    expect(offered()).not.toContain(RIGHT)
    vi.unstubAllGlobals()
  })
  it('goes back and says why when the choice cannot be saved', async () => {
    const offline = { code: 'offline', message: 'You are offline.', retryable: true }
    await hidden({ saveSettings: () => Promise.reject(offline) })
    expect(shown('Reading pane')).toBe(true)
    expect(text()).toContain('You are offline.')
  })

  it('opens nothing with J, K and the arrows, and opens with Enter', async () => {
    const { api, mail, ids } = await hidden()
    const apply = vi.spyOn(api, 'apply')
    for (let i = 0; i < 5; i++) await press('j')
    await focused(row(ids[4]!))
    await press('k')
    await focused(row(ids[3]!))
    await arrow('ArrowDown')
    await arrow('ArrowDown')
    await focused(row(ids[5]!))
    await arrow('ArrowUp')
    await focused(row(ids[4]!))
    expect(mail.openId).toBeNull()
    expect(apply).not.toHaveBeenCalled()
    await enter()
    expect(mail.openId).toBe(ids[4])
    expect(shown('Conversations')).toBe(false)
    await press('j')
    expect(mail.openId).toBe(ids[5])
    await press('k')
    expect(mail.openId).toBe(ids[4])
  })
  it('archives from the list with X, then E, and opens nothing', async () => {
    const { mail, ids } = await hidden()
    await press('j')
    await press('j')
    await press('e')
    expect(mail.threads.map((t) => t.id)).toEqual(ids)
    await press('x')
    await press('e')
    expect(mail.threads.some((t) => t.id === ids[1])).toBe(false)
    expect(mail.openId).toBeNull()
    await focused(row(ids[2]!))
  })
  it('answers nothing while selecting, as the reply would be off screen', async () => {
    const { mail, ids } = await hidden()
    await press('j')
    await enter()
    expect(mail.openId).toBe(ids[0])
    await press('x')
    expect(shown('Reading pane')).toBe(false)
    await press('r')
    expect(useCompose().draft).toBeNull()

    row(ids[0]!).dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }))
    await settle()
    const offers = document.querySelector('[role=menu]')!.textContent
    expect(offers).toContain('Archive')
    expect(offers).not.toMatch(/Reply|Forward/)
  })
  it('starts with J at the top of another mailbox, not where the last one was left', async () => {
    const { mail, ids } = await hidden()
    await mail.apply({ type: 'archive' }, { ids: ids.slice(0, 4) })
    await mail.open(ids[9]!)
    await settle()
    await click('Back to list')
    mail.go('archive')
    await settle()
    active().blur()
    await press('j')
    await focused(row(mail.threads[0]!.id))
    expect(mail.openId).toBeNull()
  })

  it.each(['Back to list', 'Escape'])('returns to the same place (%s)', async (way) => {
    const { mail, ids } = await hidden()
    // Rows of 44px here, so the ninth one starts at 352.
    scroller().scrollTop = 300
    row(ids[8]!).focus()
    await enter()
    expect(shown('Conversations')).toBe(false)
    expect(document.querySelector('#sidebar')).not.toBeNull()
    // A browser forgets this for what is off screen.
    scroller().scrollTop = 0
    await (way === 'Escape' ? press('Escape') : click(way))
    await focused(row(ids[8]!))
    expect(scroller().scrollTop).toBe(300)
    expect(mail.openId).toBeNull()
  })
  /** In a browser nothing off screen takes the focus. jsdom gives it to everything. */
  function onScreenOnly() {
    const focus = HTMLElement.prototype.focus
    const spy = vi.spyOn(HTMLElement.prototype, 'focus')
    spy.mockImplementation(function (this: HTMLElement, options) {
      if (!this.closest('[style*="display: none"]')) focus.call(this, options)
    })
    onTestFinished(() => spy.mockRestore())
  }
  it.each([
    ['the toolbar', () => control('Reply', pane('Conversation actions'))],
    [
      'the reply buttons',
      () => control('Forward', document.querySelector('main .field')!.parentElement!),
    ],
  ])('goes to the row, and on with the arrows, from a button of %s', async (_, button) => {
    const { mail, ids } = await hidden()
    onScreenOnly()
    // As in a browser, the list has no height and no rows until it is drawn again.
    Object.defineProperty(scroller(), 'offsetHeight', {
      get: () => (shown('Conversations') ? 900 : 0),
    })
    const drawAgain = () => {
      scroller().scrollTop += 1
      scroller().dispatchEvent(new Event('scroll'))
    }
    await mail.open(ids[2]!)
    await settle()
    drawAgain()
    await settle()
    expect(row(ids[2]!)).toBeNull()
    ;(button().element as HTMLElement).focus()
    expect(pane('Reading pane').contains(active())).toBe(true)
    await press('Escape')
    drawAgain()
    await vi.waitFor(() => expect(active()).toBe(row(ids[2]!)))
    await arrow('ArrowDown')
    await focused(row(ids[3]!))
  })
  it('gives the list the focus when its last unread conversation is closed', async () => {
    const { mail } = await hidden()
    await mail.apply({ type: 'markRead' }, { ids: mail.threads.slice(1).map((t) => t.id) })
    await mail.apply({ type: 'markUnread' }, { ids: [mail.threads[0]!.id] })
    onScreenOnly()
    mail.filter({ unread: true })
    await settle()
    expect(mail.threads).toHaveLength(1)
    await press('j')
    await enter()
    expect(shown('Conversations')).toBe(false)
    await press('Escape')
    expect(text()).toContain('No unread mail here')
    await focused(pane('Conversations'))
  })
  it('gives the list the focus when the last conversation in it is archived', async () => {
    const { mail } = await hidden()
    onScreenOnly()
    mail.go('inbox', { category: 'clients' })
    await settle()
    const [last, ...others] = mail.threads.map((t) => t.id)
    await mail.apply({ type: 'archive' }, { ids: others })
    await press('j')
    await enter()
    expect(mail.openId).toBe(last)
    await press('e')
    expect(mail.threads).toHaveLength(0)
    await focused(pane('Conversations'))
  })
  it('goes to the row of the conversation that stayed open during a visit to Settings', async () => {
    const { mail, ids } = await hidden()
    onScreenOnly()
    await mail.open(ids[8]!)
    useUi().openSettings()
    await settle()
    await press('Escape')
    expect(shown('Reading pane')).toBe(true)
    await press('Escape')
    await focused(row(ids[8]!))
  })
  describe('says which conversation came up in the place of the list', () => {
    const said = () => document.querySelector('#conversation-news')!.textContent
    const name = (id: number) => {
      const thread = useMail().threads.find((t) => t.id === id)!
      return `${participants(thread.participants)}, ${thread.subject}`
    }
    it('after a step, once for several, and moves no focus', async () => {
      const { mail, ids } = await hidden()
      const region = document.querySelector('#conversation-news')
      await press('j')
      await enter()
      // The row that was opened has just been read out.
      await new Promise((done) => setTimeout(done, 350))
      expect(said()).toBe('')
      const heard: (string | null)[] = []
      const watcher = new MutationObserver(() => heard.push(said()))
      watcher.observe(region!, { childList: true, characterData: true, subtree: true })
      await press('j')
      await press('j')
      await vi.waitFor(() => expect(said()).toBe(name(ids[2]!)))
      expect(heard).toEqual([name(ids[2]!)])
      watcher.disconnect()
      expect(document.querySelector('#conversation-news')).toBe(region)
      expect(active()).toBe(pane('Reading pane'))
      mail.close()
      await settle()
      expect(said()).toBe('')
    })
    it('after an action, but later than its own message', async () => {
      const { mail, ids } = await hidden()
      const next = name(ids[1]!)
      await mail.open(ids[0]!)
      await settle()
      await mail.apply({ type: 'archive' })
      await settle()
      expect(mail.openId).toBe(ids[1])
      expect(text()).toContain('Conversation archived')
      // By now a step would have been said.
      await new Promise((done) => setTimeout(done, 400))
      expect(said()).toBe('')
      await vi.waitFor(() => expect(said()).toBe(next), { timeout: 3000 })
    })
    it('not while both are on screen', async () => {
      await start()
      await press('j')
      await press('j')
      await new Promise((done) => setTimeout(done, 350))
      expect(said()).toBe('')
    })
  })

  it.each([
    ['another mailbox', () => useMail().go('sent')],
    ['another category', () => useMail().go('inbox', { category: 'cat-clients' })],
    ['the same mailbox, loaded again', () => useMail().go('inbox')],
    [
      'a search',
      () => {
        useMail().go('inbox')
        useMail().filter({ search: 'e' })
      },
    ],
  ])('starts at the top of %s, not where the last list was left', async (_, go) => {
    const { mail, ids } = await hidden()
    scroller().scrollTop = 400
    await mail.open(ids[8]!)
    await settle()
    expect(shown('Conversations')).toBe(false)
    go()
    await settle()
    expect(shown('Conversations')).toBe(true)
    expect(scroller().scrollTop).toBe(0)
  })

  it('keeps the conversation, its reply and the focus in it', async () => {
    const { api } = await start()
    const mail = useMail()
    // Every conversation in turn, until one shows a message in a frame.
    while (!document.querySelector('iframe')) await press('j')
    // Marking them as read loads the open one again, a quarter of a second later at most.
    await new Promise((done) => setTimeout(done, 300))
    await settle()
    const open = mail.openId
    const frames = vi.spyOn(api, 'messageFrame')
    const loads = vi.spyOn(api, 'thread')
    await press('r')
    await control('Message').setValue('Half a sentence')
    const same = {
      list: pane('Conversations'),
      reader: pane('Reading pane'),
      field: control('Message').element as HTMLTextAreaElement,
      frame: document.querySelector('iframe'),
    }
    same.field.setSelectionRange(4, 4)
    for (const [name, list] of [
      [HIDE, false],
      [RIGHT, true],
      [HIDE, false],
    ] as const) {
      await choose(name)
      expect(shown('Conversations')).toBe(list)
      expect(shown('Reading pane')).toBe(true)
      expect(active()).toBe(same.field)
      expect(same.field.value).toBe('Half a sentence')
      expect(same.field.selectionStart).toBe(4)
      expect(pane('Conversations')).toBe(same.list)
      expect(pane('Reading pane')).toBe(same.reader)
      expect(document.querySelector('iframe')).toBe(same.frame)
    }
    expect(mail.openId).toBe(open)
    expect(frames).not.toHaveBeenCalled()
    expect(loads).not.toHaveBeenCalled()
  })
  it('takes the key of the palette from a reply, and no other', async () => {
    await start()
    const mail = useMail()
    await press('j')
    const open = mail.openId
    await press('r')
    const field = active()
    expect(field).toBe(control('Message').element)
    for (const init of [{}, { ctrlKey: true, metaKey: true, altKey: true }])
      field.dispatchEvent(new KeyboardEvent('keydown', { key: 'k', bubbles: true, ...init }))
    for (const key of ['j', 'e', ',', 'a'])
      field.dispatchEvent(
        new KeyboardEvent('keydown', { key, bubbles: true, ctrlKey: true, metaKey: true }),
      )
    await settle()
    expect(useUi().palette).toBe(false)
    expect(useUi().screen).toBe('mail')
    expect(mail.openId).toBe(open)
    await palette()
    expect(useUi().palette).toBe(true)
    // In Chromium the field takes no typing when the dialog leaves after the focus is back.
    ;(control('Type an action or search your mail').element as HTMLElement).focus()
    let left = false
    field.addEventListener('focus', () => (left = !document.querySelector('dialog')))
    useUi().palette = false
    await settle()
    expect(active()).toBe(field)
    expect(left).toBe(true)
  })
  it('lifts a message at the bottom above the buttons of the conversation', async () => {
    const { mail, ids } = await hidden()
    vi.stubGlobal('innerHeight', 768)
    onTestFinished(() => void vi.unstubAllGlobals())
    // There is no layout here: the reply row ends 40 pixels above the bottom, as in a browser.
    const box = (top: number, bottom: number) => ({ top, bottom }) as DOMRect
    const rects = vi.spyOn(Element.prototype, 'getBoundingClientRect')
    rects.mockImplementation(function (this: Element) {
      return this.matches('[data-clear]:has(.field)') ? box(696, 728) : box(0, 0)
    })
    const toasts = () =>
      document.querySelector<HTMLElement>('[role=status][aria-live=polite].fixed')!
    Object.defineProperties(toasts(), {
      offsetTop: { get: () => 708 },
      offsetHeight: { get: () => 44 },
    })
    useUi().toast('Archived')
    await settle()
    expect(toasts().style.transform).toBe('')
    await mail.open(ids[0]!)
    await vi.waitFor(() => expect(toasts().style.transform).toBe('translateY(-64px)'))
    mail.close()
    await vi.waitFor(() => expect(toasts().style.transform).toBe(''))
  })
  it('keeps the AI panel', async () => {
    await start()
    await press('j')
    await press('i')
    const ai = pane('Ask AI')
    await choose(HIDE)
    expect(pane('Ask AI')).toBe(ai)
    await choose(RIGHT)
    expect(pane('Ask AI')).toBe(ai)
  })
  it('keeps the selection, and shows the conversation again when that ends', async () => {
    await start()
    const mail = useMail()
    const ids = mail.threads.map((t) => t.id)
    await mail.open(ids[0]!)
    mail.toggle(ids[1]!)
    mail.toggle(ids[2]!)
    await press('r')
    const field = active()
    expect(field).toBe(control('Message').element)
    await choose(HIDE)
    expect([...mail.checked]).toEqual([ids[1], ids[2]])
    expect(shown('Reading pane')).toBe(false)
    // The reply is off screen, so the list has the focus.
    await vi.waitFor(() => expect(pane('Conversations').contains(active())).toBe(true))
    await click('Clear')
    expect(shown('Reading pane')).toBe(true)
    expect(mail.openId).toBe(ids[0])
    expect(control('Message').element).toBe(field)
  })
  it('keeps the search and the place in the list', async () => {
    await start()
    const mail = useMail()
    mail.filter({ search: 'e' })
    await settle()
    await mail.open(mail.threads[1]!.id)
    await settle()
    scroller().scrollTop = 500
    await choose(HIDE)
    scroller().scrollTop = 0
    await choose(RIGHT)
    expect(scroller().scrollTop).toBe(500)
    expect(mail.search).toBe('e')
  })
  it('brings the row into view when another conversation was opened meanwhile', async () => {
    const { mail, ids } = await hidden()
    await mail.open(ids[0]!)
    await settle()
    for (let i = 0; i < 13; i++) await press('j')
    expect(mail.openIndex).toBe(13)
    await choose(RIGHT)
    expect(scroller().scrollTop).toBe(14 * 83 - 900)
    expect(active()).toBe(pane('Reading pane'))
  })
  it.each(['Reading pane', 'Resize conversation list'])(
    'gives the list the focus when what had it leaves (%s)',
    async (what) => {
      await start()
      pane(what).focus()
      await choose(HIDE)
      await focused(row(useMail().threads[0]!.id))
      expect(useMail().openId).toBeNull()
    },
  )
  it('gives the pane the focus when "Back to list" had it', async () => {
    const { mail, ids } = await hidden()
    await mail.open(ids[0]!)
    await settle()
    ;(control('Back to list').element as HTMLElement).focus()
    await choose(RIGHT)
    await focused(pane('Reading pane'))
  })
  it('leaves the keys at the top when nothing had the focus', async () => {
    const { mail, ids } = await hidden()
    await press('j')
    await focused(row(ids[0]!))
    expect(mail.openId).toBeNull()
  })
})

describe('with the reading pane below the list', () => {
  const pane = (label: string) => region(label) as HTMLElement
  const shown = (label: string) => pane(label).style.display !== 'none'
  const active = () => document.activeElement as HTMLElement
  const scroller = () => pane('Conversations').querySelector('.overflow-y-auto')!
  const vertical = async (line: HTMLElement, type: string, clientY = 0) => {
    line.dispatchEvent(new PointerEvent(type, { clientY, pointerId: 1, bubbles: true }))
    await settle()
  }
  const palette = async () => {
    active().dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'k',
        ctrlKey: true,
        metaKey: true,
        bubbles: true,
        cancelable: true,
      }),
    )
    await settle()
  }
  const choose = async (name: string) => {
    await palette()
    await click(name)
  }
  const BELOW = 'Reading pane below the list'
  /** The panes have 800 pixels, as the line about the sample mailbox takes 32. */
  const high = async (to: number) => {
    vi.stubGlobal('innerHeight', to)
    dispatchEvent(new Event('resize'))
    await settle()
  }
  async function below(replace: Parameters<typeof start>[0] = {}) {
    const { api } = await start(replace)
    onTestFinished(() => void vi.unstubAllGlobals())
    await high(832)
    await choose(BELOW)
    const mail = useMail()
    return { api, mail, ids: mail.threads.map((t) => t.id) }
  }

  it('is chosen in the palette, kept, and undone there', async () => {
    const { api } = await below()
    expect([shown('Conversations'), shown('Reading pane')]).toEqual([true, true])
    expect(document.querySelector('#sidebar')).not.toBeNull()
    expect((await api.settings()).readingPane).toBe('below')
    // There is no layout here. In a browser the box is a column, and the list has this height.
    expect(pane('Conversations').parentElement!.className).toContain('flex-col')
    expect(pane('Conversations').className).toContain('h-(--list-height)')
    expect(drawn('--list-height')).toBe('320px')
    await palette()
    const offered = [...document.querySelectorAll('#palette-list [role=option]')].map(
      (o) => o.textContent,
    )
    expect(offered).not.toContain(BELOW)
    expect(offered).toContain('Hide the reading pane')
    await click('Reading pane on the right')
    expect(pane('Conversations').parentElement!.className).not.toContain('flex-col')
    expect(list().getAttribute('aria-orientation')).toBe('vertical')
  })
  it('has the hairline of the list only on the side of the reading pane', async () => {
    await below()
    const lines = () =>
      ['border-r', 'border-b'].map((c) => pane('Conversations').classList.contains(c))
    expect(lines()).toEqual([false, true])
    await choose('Reading pane on the right')
    expect(lines()).toEqual([true, false])
  })
  it('opens with J, as both are on screen', async () => {
    const { mail, ids } = await below()
    await press('j')
    expect(mail.openId).toBe(ids[0])
    expect(shown('Conversations')).toBe(true)
    expect(() => control('Back to list')).toThrow()
  })

  it('has a horizontal line that says its height and limits', async () => {
    await below()
    const said = ['orientation', 'valuenow', 'valuemin', 'valuemax', 'valuetext', 'controls']
    expect(said.map((name) => list().getAttribute(`aria-${name}`))).toEqual([
      'horizontal',
      '320',
      '200',
      '440',
      '320 pixels',
      'conversations',
    ])
    expect(sidebar().getAttribute('aria-orientation')).toBe('vertical')
  })
  it('follows the pointer up and down, and saves once, on release', async () => {
    const { api } = await below()
    const save = vi.spyOn(api, 'saveSettings')
    const resizing = () => document.querySelector<HTMLElement>('[data-resizing]')?.dataset.resizing
    await vertical(list(), 'pointerdown', 352)
    await vertical(list(), 'pointermove', 380)
    await vertical(list(), 'pointermove', 392.4)
    expect(drawn('--list-height')).toBe('360px')
    expect(resizing()).toBe('listHeight')
    await vertical(list(), 'pointermove', 5000)
    expect(width(list())).toBe(440)
    await vertical(list(), 'pointermove', 0)
    expect(width(list())).toBe(200)
    await vertical(list(), 'pointermove', 372)
    expect(save).not.toHaveBeenCalled()
    await vertical(list(), 'pointerup', 372)
    expect(resizing()).toBeUndefined()
    expect(save).toHaveBeenCalledTimes(1)
    expect(await api.settings()).toMatchObject({ listHeight: 340, listWidth: null })
  })
  it('puts the height back on Escape without closing the message', async () => {
    const { api, mail, ids } = await below()
    await mail.open(ids[0]!)
    const save = vi.spyOn(api, 'saveSettings')
    await vertical(list(), 'pointerdown', 352)
    await vertical(list(), 'pointermove', 300)
    expect(width(list())).toBe(268)
    await key(list(), 'Escape')
    expect(width(list())).toBe(320)
    expect(mail.openId).toBe(ids[0])
    await vertical(list(), 'pointerup', 300)
    expect(save).not.toHaveBeenCalled()
  })
  it('takes the up and down arrows, Home, End and a double click', async () => {
    const { api } = await below()
    const save = vi.spyOn(api, 'saveSettings')
    await key(list(), 'ArrowRight')
    await key(list(), 'ArrowLeft')
    expect(save).not.toHaveBeenCalled()
    await key(list(), 'ArrowDown')
    expect(width(list())).toBe(336)
    expect(save).toHaveBeenCalledTimes(1)
    await key(list(), 'ArrowUp', { shiftKey: true })
    expect(width(list())).toBe(272)
    await key(list(), 'End')
    expect(width(list())).toBe(440)
    await key(list(), 'Home')
    expect((await api.settings()).listHeight).toBe(200)
    list().dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))
    await settle()
    expect(width(list())).toBe(320)
    expect((await api.settings()).listHeight).toBeNull()
    expect(useMail().openId).toBeNull()
  })
  it('puts a height back when it cannot be saved', async () => {
    const offline = { code: 'offline', message: 'You are offline.', retryable: true }
    const { api } = await below()
    vi.spyOn(api, 'saveSettings').mockRejectedValue(offline)
    await key(list(), 'ArrowDown')
    expect(width(list())).toBe(320)
    expect(text()).toContain('You are offline.')
  })

  const whole = () => document.querySelector('[data-short]') !== null
  it('gives a reply the whole pane while that is low, and keeps every word', async () => {
    const { mail, ids } = await below()
    await mail.open(ids[0]!)
    await press('r')
    await control('Message').setValue('Half a sentence')
    const field = control('Message').element as HTMLTextAreaElement
    // Three fifths of 800 pixels are just enough for both.
    expect(whole()).toBe(false)
    await high(831)
    expect(whole()).toBe(true)
    // A lower list makes room for the message again.
    await key(list(), 'ArrowUp')
    expect(whole()).toBe(false)
    await key(list(), 'ArrowDown')
    expect(whole()).toBe(true)
    await choose('Hide the reading pane')
    expect(whole()).toBe(false)
    expect(control('Message').element).toBe(field)
    expect(field.value).toBe('Half a sentence')
  })
  it('gives the reply the focus of what it hides, and of nothing else', async () => {
    const { mail, ids } = await below()
    await mail.open(ids[0]!)
    await press('r')
    ;(control('Cc, Bcc and subject').element as HTMLElement).focus()
    await high(800)
    expect(active()).toBe(control('Cc, Bcc and subject').element)
    await high(832)
    ;(control('Reply', region('Conversation actions')).element as HTMLElement).focus()
    await high(800)
    expect(active()).toBe(control('Message').element)
  })
  it('lets the review of an AI request take the pane, unless that is beside the list', async () => {
    const { api, mail, ids } = await below()
    await api.setAiKey('anthropic', 'sk-ant-synthetic')
    const { settings } = (await api.aiProviders()).find((p) => p.hasKey)!
    await api.saveAiSettings({ ...settings, conditionsConfirmed: true })
    await useAi().load()
    await mail.open(ids[0]!)
    await press('i')
    const panel = 'section[aria-label="Ask AI"]'
    const limited = () => document.querySelector(panel)!.classList.contains('max-h-[62%]')
    expect(limited()).toBe(true)
    await click('Summarise')
    expect(control('Send and summarise')).toBeTruthy()
    expect(limited()).toBe(false)
    await choose('Hide the reading pane')
    expect(limited()).toBe(false)
    await choose('Reading pane on the right')
    expect(limited()).toBe(true)
  })
  it('has messages at the bottom over the list, but not where that is not shown', async () => {
    await below()
    const toasts = () =>
      document.querySelector<HTMLElement>('[role=status][aria-live=polite].fixed')!
    expect(toasts().style.bottom).toBe('calc(480px + 1rem)')
    await key(list(), 'Home')
    expect(toasts().style.bottom).toBe('calc(600px + 1rem)')
    useMail().go('drafts')
    await settle()
    expect(toasts().style.bottom).toBe('')
    useMail().go('inbox')
    useUi().openSettings()
    await settle()
    expect(toasts().style.bottom).toBe('')
  })
  it('has them where the other layouts do while a message is written in its window', async () => {
    const { mail, ids } = await below()
    const toasts = () =>
      document.querySelector<HTMLElement>('[role=status][aria-live=polite].fixed')!
    await mail.open(ids[0]!)
    await settle()
    // There is no layout here: a reply button of the conversation, beside the window, is there.
    const rects = vi.spyOn(Element.prototype, 'getBoundingClientRect')
    onTestFinished(() => rects.mockRestore())
    rects.mockImplementation(function (this: Element) {
      const there = this.matches('main [data-clear]:has(.field)')
      return (there ? { top: 700, bottom: 732 } : { top: 0, bottom: 0 }) as DOMRect
    })
    Object.defineProperties(toasts(), {
      offsetTop: { get: () => 708 },
      offsetHeight: { get: () => 44 },
    })
    await click('New message')
    expect(toasts().style.bottom).toBe('')
    expect(toasts().className).toContain('bottom-20')
    useUi().toast('Archived')
    await vi.waitFor(() => expect(toasts().style.transform).toBe('translateY(-60px)'))
    await click('Save and close')
    expect(toasts().style.bottom).toBe('calc(480px + 1rem)')
    await vi.waitFor(() => expect(toasts().style.transform).toBe(''))
  })
  it('takes turns in a window that is too low, and comes back with the room', async () => {
    const { api, mail, ids } = await below()
    await key(list(), 'End')
    await mail.open(ids[2]!)
    await press('r')
    await control('Message').setValue('Half a sentence')
    const field = control('Message').element as HTMLTextAreaElement
    const same = [pane('Conversations'), pane('Reading pane')]
    await high(591)
    expect([shown('Conversations'), shown('Reading pane')]).toEqual([false, true])
    expect(document.querySelector('[aria-label="Resize conversation list"]')).toBeNull()
    expect(control('Back to list')).toBeTruthy()
    expect((await api.settings()).readingPane).toBe('below')
    // The chosen height gives way first, and returns too.
    await high(592)
    expect([shown('Conversations'), shown('Reading pane')]).toEqual([true, true])
    expect(width(list())).toBe(200)
    await high(832)
    expect(width(list())).toBe(440)
    expect([pane('Conversations'), pane('Reading pane')]).toEqual(same)
    expect(active()).toBe(field)
    expect(field.value).toBe('Half a sentence')
  })
  it('works without the sidebar beside it, and gives way where only one column fits', async () => {
    await below()
    await resizeWindow(700)
    expect(document.querySelector('#sidebar')).toBeNull()
    await key(list(), 'ArrowDown')
    expect(width(list())).toBe(336)
    await resizeWindow(679)
    expect([shown('Conversations'), shown('Reading pane')]).toEqual([true, false])
  })
  it('gives a row the focus when the line had it and goes', async () => {
    const { mail, ids } = await below()
    list().focus()
    await high(500)
    await vi.waitFor(() => expect(active().closest('li')?.dataset.id).toBe(String(ids[0])))
    expect(mail.openId).toBeNull()
  })
  it.each(['Reading pane on the right', 'Hide the reading pane'])(
    'keeps the open row in view when the list gets lower (from: %s)',
    async (from) => {
      const { mail, ids } = await below()
      await choose(from)
      await mail.open(ids[8]!)
      await settle()
      // There is no layout here: every element is 900 pixels high until this says otherwise.
      const view = scroller()
      expect(view.scrollTop).toBe(0)
      Object.defineProperty(view, 'clientHeight', {
        get: () => (pane('Conversations').matches('.border-b') ? 210 : 900),
      })
      await choose(BELOW)
      expect(view.scrollTop).toBe(9 * 44 - 210)
    },
  )
  const home = () => key(list(), 'Home')
  const lowest = () => high(592)
  it.each([
    ['open row', 'the line under it moves', home],
    ['open row', 'the window gets lower', lowest],
    ['row with the focus', 'the line under it moves', home],
    ['row with the focus', 'the window gets lower', lowest],
  ])('keeps the %s in view when %s', async (which, _, lower) => {
    const { mail, ids } = await below()
    const view = scroller()
    // The header has the rest of the height.
    Object.defineProperty(view, 'clientHeight', { get: () => usePanes().listHeight - 48 })
    if (which === 'open row') await mail.open(ids[5]!)
    else view.querySelector<HTMLElement>(`[data-id="${ids[5]}"] [data-row] > button`)!.focus()
    await settle()
    expect(view.scrollTop).toBe(0)
    await lower()
    expect(view.clientHeight).toBe(200 - 48)
    expect(view.scrollTop).toBe(6 * 44 - view.clientHeight)
  })
  it('leaves the focus on the last row when the list gets higher', async () => {
    // What a browser calls once it has drawn the new height, which is after it has scrolled.
    const drawnAgain: (() => void)[] = []
    vi.stubGlobal(
      'ResizeObserver',
      class {
        constructor(call: (entries: unknown[]) => void) {
          drawnAgain.push(() => call([{}]))
        }
        observe() {}
        unobserve() {}
        disconnect() {}
      },
    )
    const { ids } = await below()
    const view = scroller()
    const get = () => (pane('Conversations').matches('.border-b') ? 210 : 1400)
    for (const size of ['clientHeight', 'offsetHeight']) Object.defineProperty(view, size, { get })
    drawnAgain.forEach((call) => call())
    const scrollTo = async (top: number) => {
      view.scrollTop = top
      view.dispatchEvent(new Event('scroll'))
      await settle()
    }
    await scrollTo(ids.length * 44 - 210)
    const last = document.querySelector<HTMLElement>(
      `[data-id="${ids.at(-1)}"] [data-row] > button`,
    )!
    last.focus()
    await choose('Hide the reading pane')
    // A browser scrolls back like this, as there is nothing left below.
    await scrollTo(0)
    expect(active()).toBe(last)
  })
})

describe('the View button', () => {
  const pane = (label: string) => region(label) as HTMLElement
  const active = () => document.activeElement as HTMLElement
  /** The one above the list, or beside "Back to list". jsdom finds both, also off screen. */
  const button = (label = 'Conversations') => control('View', pane(label)).element as HTMLElement
  const menu = () => document.querySelector<HTMLElement>('[role=menu][aria-label=View]')
  const items = () => [...menu()!.querySelectorAll<HTMLElement>('[role^=menuitem]')]
  const ticked = () =>
    items()
      .filter((item) => item.ariaChecked === 'true')
      .map((item) => item.querySelector('span')!.textContent)
  async function open(label?: string) {
    button(label).focus()
    button(label).click()
    await settle()
  }
  async function pick(name: string, label?: string) {
    await open(label)
    await click(new RegExp(`^${name}`), menu()!)
  }
  /** What is off screen does not take the focus in a browser, but does in jsdom. */
  function hiddenTakesNoFocus() {
    const focus = HTMLElement.prototype.focus
    const spy = vi.spyOn(HTMLElement.prototype, 'focus').mockImplementation(function (
      this: HTMLElement,
      options,
    ) {
      const off = '[style*="display: none"], [data-short] .short\\:hidden'
      if (!this.closest(off)) focus.call(this, options)
    })
    onTestFinished(() => spy.mockRestore())
  }

  it('has one group of three choices, and a checkbox', async () => {
    await start()
    expect(button().getAttribute('aria-haspopup')).toBe('menu')
    await open()
    const group = menu()!.querySelector('[role=group]')!
    expect(group.getAttribute('aria-label')).toBe('Reading pane')
    expect(
      items().map((item) => [
        item.getAttribute('role'),
        item.textContent,
        item.ariaChecked,
        group.contains(item),
      ]),
    ).toEqual([
      ['menuitemradio', 'On the right', 'true', true],
      ['menuitemradio', 'Below the list', 'false', true],
      ['menuitemradio', 'Hidden', 'false', true],
      ['menuitemcheckbox', 'Show sidebar', 'true', false],
    ])
    expect(menu()!.contains(active())).toBe(true)
  })
  it('keeps what is chosen, and ticks it', async () => {
    const { api } = await start()
    await pick('Below the list')
    expect(usePanes().reading).toBe('below')
    await pick('Show sidebar')
    expect(await api.settings()).toMatchObject({ readingPane: 'below', sidebarHidden: true })
    expect(control('Mailboxes', pane('Conversations'))).toBeTruthy()
    await open()
    expect(ticked()).toEqual(['Below the list'])
    await click('Show sidebar', menu()!)
    expect((await api.settings()).sidebarHidden).toBe(false)
  })
  it('shows the choice, and says what needs a larger window', async () => {
    await start()
    onTestFinished(() => void vi.unstubAllGlobals())
    const NEEDS = 'Needs a larger window'
    const said = async (width: number, height = 900) => {
      vi.stubGlobal('innerHeight', height)
      await resizeWindow(width)
      await open()
      expect(ticked()).toEqual(['On the right', 'Show sidebar'])
      const names = items().filter((item) => item.textContent!.includes(NEEDS))
      active().dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
      await settle()
      return names.map((item) => item.querySelector('span')!.textContent)
    }
    expect(await said(1320)).toEqual([])
    expect(await said(1320, 500)).toEqual(['Below the list'])
    expect(await said(700)).toEqual(['Show sidebar'])
    expect(await said(640)).toEqual(['On the right', 'Below the list', 'Show sidebar'])
  })
  it('is beside "Back to list", with Mailboxes while the sidebar is away', async () => {
    await start()
    const row = () =>
      [...control('Back to list').element.parentElement!.querySelectorAll('button')].map(
        (b) => b.ariaLabel ?? b.textContent!.trim(),
      )
    await press('j')
    // Both are on screen, and one button is enough.
    expect(() => button('Reading pane')).toThrow()
    await pick('Hidden')
    expect(row()).toEqual(['Back to list', 'View'])
    await pick('Show sidebar', 'Reading pane')
    expect(row()).toEqual(['Mailboxes', 'Back to list', 'View'])
    const mail = useMail()
    mail.setSync({
      accountId: mail.accounts[0]!.id,
      phase: 'error',
      lastSuccess: null,
      message: 'Refused',
    })
    await settle()
    expect(row()[0]).toBe('Mailboxes, sync problem')
    await click(/^Mailboxes/, pane('Reading pane'))
    expect(document.querySelector('[role=dialog] #sidebar')).not.toBeNull()
  })
  it('gives way to the selection', async () => {
    await start()
    useMail().toggle(useMail().threads[0]!.id)
    await settle()
    expect(() => button()).toThrow()
  })
  it('has the focus after each choice, wherever it is then', async () => {
    await start()
    await press('j')
    const open = useMail().openId
    hiddenTakesNoFocus()
    let at = 'Conversations'
    for (const [name, to] of [
      ['Hidden', 'Reading pane'],
      ['Show sidebar', 'Reading pane'],
      ['On the right', 'Conversations'],
      ['Below the list', 'Conversations'],
      ['Hidden', 'Reading pane'],
      ['Below the list', 'Conversations'],
    ] as const) {
      await pick(name, at)
      expect(menu()).toBeNull()
      expect(active()).toBe(button(to))
      at = to
    }
    expect(useMail().openId).toBe(open)
  })
  it('gives the focus to the pane when a reply has taken the place of the button', async () => {
    await start()
    onTestFinished(() => void vi.unstubAllGlobals())
    await press('j')
    await press('r')
    vi.stubGlobal('innerHeight', 480)
    dispatchEvent(new Event('resize'))
    await settle()
    hiddenTakesNoFocus()
    await pick('Hidden')
    expect(pane('Reading pane').contains(active())).toBe(true)
    expect(active()).not.toBe(button('Reading pane'))
  })
  it('goes back with the choice when that cannot be saved', async () => {
    const offline = { code: 'offline', message: 'You are offline.', retryable: true }
    await start({ saveSettings: () => Promise.reject(offline) })
    await press('j')
    hiddenTakesNoFocus()
    await pick('Hidden')
    expect(text()).toContain('You are offline.')
    expect(active()).toBe(button())
  })
  it('closes its menu when the window changes the layout, and keeps the focus', async () => {
    await start()
    onTestFinished(() => void vi.unstubAllGlobals())
    await press('j')
    hiddenTakesNoFocus()
    await open()
    await resizeWindow(640)
    expect(menu()).toBeNull()
    expect(active()).toBe(button('Reading pane'))
  })
  it('leaves the row the focus when the conversation is closed with Escape', async () => {
    await start()
    await press('j')
    const { openId } = useMail()
    await pick('Hidden')
    button('Reading pane').focus()
    await press('Escape')
    await vi.waitFor(() =>
      expect(active().closest('[data-id]')?.getAttribute('data-id')).toBe(String(openId)),
    )
  })
})

describe('the layout in Settings', () => {
  const NEEDS = 'Needs a larger window'
  const pressed = (row: string) =>
    [...region(row).querySelectorAll('[aria-pressed=true]')].map((b) => b.textContent!.trim())
  /** The rows of sizes, in their order. */
  const sizes = () =>
    [...document.querySelectorAll('main [role=group]')]
      .map((group) => group.getAttribute('aria-label')!)
      .filter((name) => /width|height/.test(name))
  const note = (row: string) => region(row).parentElement!.textContent!.includes(NEEDS)
  const needing = (row: string) =>
    [...region(row).querySelectorAll(`[aria-description="${NEEDS}"]`)].map((b) =>
      b.textContent!.trim(),
    )
  async function open(replace: Parameters<typeof start>[0] = {}) {
    const { api } = await start(replace)
    onTestFinished(() => void vi.unstubAllGlobals())
    useUi().openSettings('general')
    await settle()
    return api
  }

  it('is chosen in two rows, and kept', async () => {
    const api = await open()
    expect(pressed('Reading pane')).toEqual(['On the right'])
    expect(pressed('Sidebar')).toEqual(['Shown'])
    await click('Below the list', region('Reading pane'))
    await click('Hidden', region('Sidebar'))
    expect(await api.settings()).toMatchObject({ readingPane: 'below', sidebarHidden: true })
    expect(pressed('Reading pane')).toEqual(['Below the list'])
    expect(pressed('Sidebar')).toEqual(['Hidden'])
    useUi().screen = 'mail'
    await settle()
    expect(usePanes().reading).toBe('below')
    expect(document.querySelector('#sidebar')).toBeNull()
  })
  it('offers only the sizes that the layout uses, and says once how to drag', async () => {
    await open()
    const drags = () => text().split('You can also drag').length - 1
    expect(sizes()).toEqual(['Sidebar width', 'Conversation list width'])
    expect(drags()).toBe(1)
    await click('Hidden', region('Sidebar'))
    expect(sizes()).toEqual(['Conversation list width'])
    expect(drags()).toBe(1)
    await click('Below the list', region('Reading pane'))
    expect(sizes()).toEqual(['Conversation list height'])
    await click('Hidden', region('Reading pane'))
    expect(sizes()).toEqual([])
    await click('Shown', region('Sidebar'))
    expect(sizes()).toEqual(['Sidebar width'])
  })
  it('sets the height of the list, which gives way to the window', async () => {
    const api = await open()
    vi.stubGlobal('innerHeight', 832)
    await resizeWindow(1320)
    await click('Below the list', region('Reading pane'))
    const height = 'Conversation list height'
    expect(pressed(height)).toEqual(['Standard'])
    await click('Short', region(height))
    expect((await api.settings()).listHeight).toBe(200)
    expect(drawn('--list-height')).toBe('200px')
    await click('Tall', region(height))
    expect((await api.settings()).listHeight).toBe(640)
    expect(pressed(height)).toEqual(['Tall'])
    expect(drawn('--list-height')).toBe('440px')
    await click('Standard', region(height))
    expect((await api.settings()).listHeight).toBeNull()
    expect(drawn('--list-height')).toBe('320px')
  })
  it('says when the choice needs a larger window, and keeps its size', async () => {
    await open()
    vi.stubGlobal('innerHeight', 500)
    await resizeWindow(1320)
    expect([note('Reading pane'), note('Sidebar')]).toEqual([false, false])
    expect(needing('Reading pane')).toEqual(['Below the list'])
    await click('Below the list', region('Reading pane'))
    expect(note('Reading pane')).toBe(true)
    expect(sizes()).toContain('Conversation list height')
    await resizeWindow(700)
    expect(note('Sidebar')).toBe(true)
    expect(needing('Sidebar')).toEqual(['Shown'])
    expect(pressed('Sidebar')).toEqual(['Shown'])
    await click('Hidden', region('Sidebar'))
    await click('Hidden', region('Reading pane'))
    expect([note('Reading pane'), note('Sidebar')]).toEqual([false, false])
  })
  it('goes back, with the reason, when it cannot be saved', async () => {
    const offline = { code: 'offline', message: 'You are offline.', retryable: true }
    await open({ saveSettings: () => Promise.reject(offline) })
    await click('Below the list', region('Reading pane'))
    expect(pressed('Reading pane')).toEqual(['On the right'])
    expect(text()).toContain('You are offline.')
  })
})

describe('without the sidebar', () => {
  const pane = (label: string) => region(label) as HTMLElement
  const beside = () => document.querySelector('nav#sidebar:not([role=dialog] *)') !== null
  const drawer = () => document.querySelector('[role=dialog] #sidebar')
  const active = () => document.activeElement as HTMLElement
  const focusOn = (name: string | RegExp, scope?: Element) =>
    (control(name, scope).element as HTMLElement).focus()
  /** From what has the focus, which the palette then gives back. */
  async function toggle() {
    active().dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'k',
        ctrlKey: true,
        metaKey: true,
        bubbles: true,
        cancelable: true,
      }),
    )
    await settle()
    await click('Show or hide the sidebar')
  }

  it('is chosen in the palette, kept, and undone there', async () => {
    const { api } = await start()
    expect(() => control(/^Mailboxes/)).toThrow()
    await toggle()
    expect(beside()).toBe(false)
    expect(document.querySelector('[aria-label="Resize sidebar"]')).toBeNull()
    expect(control('Mailboxes')).toBeTruthy()
    expect((await api.settings()).sidebarHidden).toBe(true)
    await toggle()
    expect(beside()).toBe(true)
    expect(() => control(/^Mailboxes/)).toThrow()
    expect((await api.settings()).sidebarHidden).toBe(false)
  })
  it('comes back, with the reason, when the choice cannot be saved', async () => {
    const offline = { code: 'offline', message: 'You are offline.', retryable: true }
    await start({ saveSettings: () => Promise.reject(offline) })
    await toggle()
    expect(beside()).toBe(true)
    expect(text()).toContain('You are offline.')
  })
  it('opens the mailboxes over the mail, also from Drafts and Outbox', async () => {
    await start()
    await toggle()
    for (const [name, at] of [
      ['Drafts', 'drafts'],
      ['Outbox', 'scheduled'],
      ['Inbox', 'inbox'],
    ] as const) {
      focusOn('Mailboxes')
      await click('Mailboxes')
      expect(drawer()).not.toBeNull()
      expect(drawer()!.contains(active())).toBe(true)
      await click(new RegExp(`^${name}`), drawer()!)
      expect(drawer()).toBeNull()
      expect(useMail().place).toBe(at)
      expect(beside()).toBe(false)
    }
  })
  it('gives the button the focus back when the mailboxes are closed', async () => {
    await start()
    await toggle()
    focusOn('Mailboxes')
    await click('Mailboxes')
    active().dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    await settle()
    expect(drawer()).toBeNull()
    expect(active()).toBe(control('Mailboxes').element)
  })
  it.each([
    ['inbox', 'Reading pane', 'Conversations'],
    ['drafts', 'Drafts', 'Drafts'],
  ] as const)('gives the focus to what is shown when it leaves (%s)', async (place, to, back) => {
    await start()
    useMail().go(place)
    await settle()
    focusOn(/^Sent/, pane('Mailboxes'))
    await toggle()
    expect(active()).toBe(pane(to))
    // Its button leaves in turn. It was in the header of the list, which goes to a row.
    focusOn('Mailboxes')
    await toggle()
    expect(pane(back).contains(active())).toBe(true)
  })
  it('does so too when the window gets too narrow for it and for the reading pane', async () => {
    await start()
    focusOn('Edit', pane('Mailboxes'))
    await resizeWindow(640)
    expect(active()).not.toBe(document.body)
    vi.unstubAllGlobals()
  })
  it('gives the focus to the row of the open conversation', async () => {
    await start()
    await press('j')
    sidebar().focus()
    await toggle()
    expect(active().closest('[data-id]')?.getAttribute('data-id')).toBe(String(useMail().openId))
  })
  it('leaves the panes, a reply and the focus in it as they are', async () => {
    await start()
    await press('j')
    await press('r')
    const field = control('Message').element as HTMLTextAreaElement
    await control('Message').setValue('Half a sentence')
    const same = [pane('Conversations'), pane('Reading pane')]
    for (let i = 0; i < 2; i++) {
      await toggle()
      expect(active()).toBe(field)
      expect(field.value).toBe('Half a sentence')
      expect([pane('Conversations'), pane('Reading pane')]).toEqual(same)
    }
  })

  describe('at the top left, under the window buttons of macOS', () => {
    // How much room there is was measured in a browser. There is no layout here.
    const inset = (el: Element) => el.classList.contains('titlebar-inset')
    const drags = (el: Element) => el.hasAttribute('data-tauri-drag-region')
    const top = () => pane('Conversations').firstElementChild!

    it('leaves room above the list, and the same while selecting', async () => {
      await start()
      expect(inset(top())).toBe(false)
      useMail().toggle(useMail().threads[0]!.id)
      await settle()
      expect(inset(top())).toBe(false)
      await toggle()
      expect([inset(top()), drags(top())]).toEqual([true, true])
      useMail().checked = new Set()
      await settle()
      expect([inset(top()), drags(top())]).toEqual([true, true])
    })
    it('leaves room above Drafts', async () => {
      await start()
      useMail().go('drafts')
      await settle()
      const header = () => pane('Drafts').querySelector('header')!
      expect(inset(header())).toBe(false)
      await toggle()
      expect([inset(header()), drags(header())]).toEqual([true, true])
    })
    it('leaves room above "Back to list", which drags the window', async () => {
      await start()
      const first = () => pane('Reading pane').firstElementChild!
      await press('j')
      await toggle()
      // The list is on the left of it.
      expect(inset(first())).toBe(false)
      await useSettings().update({ readingPane: 'hidden' })
      await settle()
      expect([inset(first()), drags(first())]).toEqual([true, true])
      expect(drags(control('Back to list').element.parentElement!)).toBe(true)
      await toggle()
      expect(inset(first())).toBe(false)
      expect(drags(control('Back to list').element.parentElement!)).toBe(true)
    })
    it('does so too where the window has no room for the sidebar', async () => {
      await start()
      await resizeWindow(800)
      expect(inset(top())).toBe(true)
      vi.unstubAllGlobals()
    })
  })
})
