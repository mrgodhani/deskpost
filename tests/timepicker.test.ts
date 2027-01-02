import { mount } from '@vue/test-utils'
import { createPinia, setActivePinia } from 'pinia'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import TimeMenu from '@/components/mail/TimeMenu.vue'
import {
  addDays,
  addMonths,
  dayOf,
  firstWeekday,
  readTime,
  timeOn,
  weeksOf,
  writeTime,
} from '@/lib/calendar'
import { fullDate } from '@/lib/format'
import { control, region, setTime, settle } from './helpers'

const day = (y: number, m: number, d: number) => new Date(y, m - 1, d)
const active = () => document.activeElement as HTMLElement

afterEach(() => {
  vi.useRealTimers()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('days', () => {
  it('keeps to midnight, and to the last day of a shorter month', () => {
    expect(addDays(day(2026, 12, 31), 1)).toEqual(day(2027, 1, 1))
    expect(addMonths(day(2027, 1, 31), 1)).toEqual(day(2027, 2, 28))
    expect(addMonths(day(2028, 2, 29), 12)).toEqual(day(2029, 2, 28))
    expect(addMonths(day(2027, 1, 15), -1)).toEqual(day(2026, 12, 15))
    // Every day of a year, so also those on which the clocks change.
    for (let i = 0; i < 366; i++) {
      const at = timeOn(addDays(day(2027, 1, 1), i), 9 * 60)
      expect([new Date(at).getHours(), new Date(at).getMinutes()]).toEqual([9, 0])
      expect(dayOf(at)).toEqual(addDays(day(2027, 1, 1), i))
    }
  })

  it.each([0, 1, 6])('makes six whole weeks that start on day %i', (first) => {
    for (let month = 1; month <= 12; month++) {
      const weeks = weeksOf(day(2027, month, 1), first)
      expect(weeks.map((w) => [w.length, w[0]!.getDay()])).toEqual(Array(6).fill([7, first]))
      const days = weeks.flat()
      expect(days.findIndex((d) => d.getDate() === 1)).toBeLessThan(7)
      expect(days.filter((d) => d.getMonth() === month - 1)).toHaveLength(
        new Date(2027, month, 0).getDate(),
      )
    }
  })

  it('starts the week as the region does', () => {
    expect([firstWeekday('en-CA'), firstWeekday('en-GB'), firstWeekday('ar-EG')]).toEqual([0, 1, 6])
  })

  // Engines have one of the two, or both, and so does Node. So each is made here.
  it.each([
    ['a newer engine', { getWeekInfo: () => ({ firstDay: 1 }), weekInfo: undefined }, 1],
    ['an older engine', { getWeekInfo: undefined, weekInfo: { firstDay: 1 } }, 1],
    ['one that does not know', { getWeekInfo: undefined, weekInfo: undefined }, 0],
  ])('finds the start of the week in %s', (_what, has, first) => {
    class Locale {
      constructor() {
        Object.assign(this, has)
      }
    }
    vi.spyOn(Intl, 'Locale').mockImplementation(Locale as never)
    expect(firstWeekday('en-GB')).toBe(first)
  })
})

describe('a typed time', () => {
  it.each([
    ['9', 9, 0],
    ['9:30', 9, 30],
    ['930', 9, 30],
    ['9.30', 9, 30],
    ['1530', 15, 30],
    ['3 pm', 15, 0],
    ['3p', 15, 0],
    ['3:15 p.m.', 15, 15],
    ['3:15\u202fPM', 15, 15],
    ['12 am', 0, 0],
    ['12 pm', 12, 0],
    ['12', 12, 0],
    ['0:05', 0, 5],
    [' 23:59 ', 23, 59],
  ])('reads %j', (text, hours, minutes) => {
    expect(readTime(text, true)).toBe(hours * 60 + minutes)
    expect(readTime(text, false)).toBe(hours * 60 + minutes)
  })
  it.each(['', '9:', '24:00', '9:60', '13 pm', '0 am', 'noon', '9:3', '12345'])(
    'does not guess at %j',
    (text) => expect(readTime(text, true)).toBeNull(),
  )
  it('takes 3 alone as the afternoon only on a clock of twelve hours', () => {
    expect([readTime('3', true), readTime('3', false)]).toEqual([15 * 60, 3 * 60])
    expect([readTime('03', true), readTime('3 am', true)]).toEqual([3 * 60, 3 * 60])
  })
  it.each(['en-US', 'en-CA', 'de-DE', 'ko-KR', 'ar-EG', 'ja-JP'])(
    'writes what it can read again (%s)',
    (language) => {
      const Real = Intl.DateTimeFormat
      const real = Date.prototype.toLocaleTimeString
      vi.spyOn(Intl, 'DateTimeFormat').mockImplementation(function (_: unknown, o: unknown) {
        return new Real(language, o as Intl.DateTimeFormatOptions)
      } as never)
      vi.spyOn(Date.prototype, 'toLocaleTimeString').mockImplementation(function (
        this: Date,
        asked,
        o,
      ) {
        return real.call(this, typeof asked === 'string' ? asked : language, o)
      })
      for (let m = 0; m < 24 * 60; m += 15) expect(readTime(writeTime(m))).toBe(m)
    },
  )
})

describe('the picker', () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ['Date'], now: new Date(2027, 0, 6, 10, 12) })
    setActivePinia(createPinia())
  })
  async function open() {
    const menu = mount(TimeMenu, {
      props: { label: 'Send later', note: 'A note', action: 'Schedule', open: true },
      attachTo: document.body,
    })
    await settle()
    return menu
  }
  const form = () => region('Choose a date and time')
  const chosen = () => form().querySelector<HTMLElement>('[aria-selected=true] button')!
  const month = () => form().querySelector('h2')!.textContent!.trim()
  const named = (d: Date) => d.toLocaleDateString([], { month: 'long', year: 'numeric' })
  const says = () => form().querySelector('p')!.textContent!.trim()
  const time = () => control('Time').element as HTMLInputElement
  const at = (d: Date) => String(d.getTime())
  const button = (d: Date) => form().querySelector<HTMLButtonElement>(`[data-day="${at(d)}"]`)!
  async function key(name: string, init: KeyboardEventInit = {}) {
    active().dispatchEvent(
      new KeyboardEvent('keydown', { key: name, bubbles: true, cancelable: true, ...init }),
    )
    await settle()
  }
  async function submit() {
    form().dispatchEvent(new Event('submit', { cancelable: true }))
    await settle()
  }

  it('starts with tomorrow at nine, and says what it would pick', async () => {
    const menu = await open()
    const nine = new Date(2027, 0, 7, 9).getTime()
    expect(chosen().dataset.day).toBe(at(day(2027, 1, 7)))
    expect(says()).toBe(fullDate(nine))
    await submit()
    expect(menu.emitted('pick')).toEqual([[nine]])
  })

  it('suggests a time that is still ahead on the day that is chosen', async () => {
    vi.setSystemTime(new Date(2027, 0, 6, 14, 12))
    await open()
    button(day(2027, 1, 6)).click()
    await settle()
    expect(says()).toBe(fullDate(new Date(2027, 0, 6, 15).getTime()))
    button(day(2027, 1, 8)).click()
    await settle()
    expect(says()).toBe(fullDate(new Date(2027, 0, 8, 9).getTime()))

    // Not once the time is the person's own.
    await control('Time').setValue('8:00')
    button(day(2027, 1, 6)).click()
    await settle()
    expect(time().value).toBe('8:00')
    expect(form().querySelector('[role=alert]')!.textContent).toContain('has passed')
  })

  it('has a last minute to suggest late at night', async () => {
    vi.setSystemTime(new Date(2027, 0, 6, 23, 20))
    await open()
    button(day(2027, 1, 6)).click()
    await settle()
    expect(says()).toBe(fullDate(new Date(2027, 0, 6, 23, 59).getTime()))
  })

  it('stays where it is when the week before is over', async () => {
    await open()
    button(day(2027, 1, 8)).click()
    await settle()
    await key('ArrowUp')
    expect(active()).toBe(button(day(2027, 1, 8)))
  })

  it('starts afresh each time it opens', async () => {
    const menu = await open()
    await setTime(new Date(2027, 1, 20, 17).getTime())
    await menu.setProps({ open: false })
    vi.setSystemTime(new Date(2027, 0, 9, 10))
    await menu.setProps({ open: true })
    await settle()
    expect(says()).toBe(fullDate(new Date(2027, 0, 10, 9).getTime()))
  })

  it.each<[string, KeyboardEventInit, Date]>([
    ['ArrowRight', {}, day(2027, 1, 21)],
    ['ArrowLeft', {}, day(2027, 1, 19)],
    ['ArrowDown', {}, day(2027, 1, 27)],
    ['ArrowUp', {}, day(2027, 1, 13)],
    ['PageDown', {}, day(2027, 2, 20)],
    ['PageDown', { shiftKey: true }, day(2028, 1, 20)],
    // Not before today.
    ['PageUp', {}, day(2027, 1, 6)],
  ])('moves and chooses with %s %o', async (name, init, to) => {
    await open()
    button(day(2027, 1, 20)).click()
    await settle()
    expect(active()).toBe(button(day(2027, 1, 20)))
    await key(name, init)
    expect(active()).toBe(button(to))
    expect(chosen()).toBe(active())
    expect(month()).toBe(named(to))
  })

  it('goes to both ends of a week, wherever that starts', async () => {
    await open()
    button(day(2027, 1, 20)).click()
    await settle()
    await key('Home')
    const start = new Date(Number(chosen().dataset.day))
    expect(start.getDay()).toBe(firstWeekday())
    await key('End')
    expect(chosen().dataset.day).toBe(at(addDays(start, 6)))
  })

  it('looks at other months without choosing, and not at past ones', async () => {
    await open()
    const before = control('Previous month')
    expect(before.attributes('aria-disabled')).toBe('true')
    await before.trigger('click')
    expect(month()).toBe(named(day(2027, 1, 1)))
    expect(button(day(2027, 1, 5)).disabled).toBe(true)
    expect(button(day(2027, 1, 6)).disabled).toBe(false)
    expect(button(day(2027, 1, 6)).getAttribute('aria-current')).toBe('date')

    await control('Next month').trigger('click')
    await control('Next month').trigger('click')
    expect(month()).toBe(named(day(2027, 3, 1)))
    expect(says()).toBe(fullDate(new Date(2027, 0, 7, 9).getTime()))
    // Tab still reaches a day, although the chosen one is out of sight.
    expect([...form().querySelectorAll('[data-day][tabindex="0"]')]).toEqual([
      button(day(2027, 3, 1)),
    ])
    expect(control('Previous month').attributes('aria-disabled')).toBeUndefined()
  })

  it('steps the time by quarters of an hour, and around midnight', async () => {
    await open()
    time().focus()
    await control('Time').setValue('9:10')
    await key('ArrowUp')
    expect(readTime(time().value)).toBe(9 * 60 + 15)
    // What a screen reader says as it changes.
    expect(time().getAttribute('aria-valuetext')).toBe(time().value)
    await control('Time').setValue('9:10')
    await key('ArrowDown')
    expect(readTime(time().value)).toBe(9 * 60)
    await control('Time').setValue('23:50')
    await key('ArrowUp')
    expect(readTime(time().value)).toBe(0)
    await key('ArrowDown')
    expect(readTime(time().value)).toBe(23 * 60 + 45)
  })

  it('complains about half a time only once it is left', async () => {
    const menu = await open()
    await control('Time').setValue('9:')
    expect(time().getAttribute('aria-invalid')).toBe('false')
    await submit()
    expect(menu.emitted('pick')).toBeUndefined()
    expect(active()).toBe(time())
    expect(time().getAttribute('aria-invalid')).toBe('true')
    expect(form().querySelector('[role=alert]')!.textContent).toContain('Type a time, such as')
    await control('Time').setValue('15:30')
    expect(form().querySelector('[role=alert]')).toBeNull()
    await control('Time').trigger('blur')
    expect(time().value).toBe(writeTime(15 * 60 + 30))
  })

  it('does not pick a time that passes while the menu is open', async () => {
    const menu = await open()
    await setTime(new Date(2027, 0, 6, 10, 30).getTime())
    expect(form().querySelector('[role=alert]')).toBeNull()
    vi.setSystemTime(new Date(2027, 0, 6, 10, 31))
    await submit()
    expect(menu.emitted('pick')).toBeUndefined()
    expect(form().querySelector('[role=alert]')!.textContent).toContain('has passed')
  })

  it.each([
    [1320, 540],
    [556, 540],
    [555, 272],
  ])('in a window of %i is %i wide', async (room, width) => {
    vi.stubGlobal('innerWidth', room)
    await open()
    expect(region('Send later').getAttribute('style')).toContain(`width: ${width}px`)
  })
})
