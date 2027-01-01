import { describe, expect, it, vi } from 'vitest'
import { toAppError } from '@/lib/api'
import { COMMANDS, createKeyReader, keyParts } from '@/lib/commands'
import {
  cost,
  fileSize,
  initials,
  isEmail,
  listDate,
  parseAddresses,
  readMailto,
  participants,
  relative,
  sentence,
} from '@/lib/format'
import { localInput, snoozeChoices } from '@/lib/snooze'

const at = (y: number, m: number, d: number, h = 12) => new Date(y, m - 1, d, h).getTime()

describe('dates', () => {
  const now = at(2026, 12, 16, 15)
  it('shortens a date by how long ago it was', () => {
    expect(listDate(at(2026, 12, 16, 9), now)).toMatch(/9/)
    expect(listDate(at(2026, 12, 15, 23), now)).toBe('Yesterday')
    expect(listDate(at(2026, 12, 12), now)).toBe(
      new Date(at(2026, 12, 12)).toLocaleDateString([], { weekday: 'short' }),
    )
    expect(listDate(at(2026, 3, 2), now)).not.toContain('2026')
    expect(listDate(at(2024, 3, 2), now)).toContain('2024')
  })
  it('describes recent times relative to now', () => {
    expect(relative(now - 10_000, now)).toBe('just now')
    expect(relative(now - 5 * 60_000, now)).toBe('5 min ago')
    expect(relative(now - 3 * 3_600_000, now)).toBe('3 h ago')
    expect(relative(now - 30 * 3_600_000, now)).toBe('Yesterday')
  })
})

describe('sentences', () => {
  it('end in one stop, also after a time that has its own', () => {
    expect(sentence('Snoozed until 17:50')).toBe('Snoozed until 17:50.')
    expect(sentence('Snoozed until 5:50 p.m.')).toBe('Snoozed until 5:50 p.m.')
  })
})

describe('addresses', () => {
  it('reads names, plain addresses and mixed separators', () => {
    expect(parseAddresses('"Nair, Priya" <priya@a.example>; bo@b.example\ncy@c.example')).toEqual({
      valid: [
        { name: 'Nair, Priya', email: 'priya@a.example' },
        { name: null, email: 'bo@b.example' },
        { name: null, email: 'cy@c.example' },
      ],
      invalid: [],
    })
  })
  it('reports what is not an address and ignores empty parts', () => {
    expect(parseAddresses('nobody, , a@b')).toEqual({ valid: [], invalid: ['nobody', 'a@b'] })
    expect(isEmail('a b@c.example')).toBe(false)
  })
  it('names participants compactly', () => {
    const p = (name: string) => ({ name, email: `${name}@x.example` })
    expect(participants([])).toBe('No sender')
    expect(participants([p('Ada Lovelace')])).toBe('Ada Lovelace')
    expect(participants([p('Ada L'), p('Bo M')])).toBe('Ada, Bo')
    expect(participants([p('A'), p('B'), p('C'), p('D')])).toBe('A, B +2')
    expect(initials({ name: null, email: '' })).toBe('?')
    expect(initials(p('Ada King Lovelace'))).toBe('AL')
  })
})

describe('numbers', () => {
  it('formats sizes and costs without false precision', () => {
    expect([fileSize(12), fileSize(1536), fileSize(20 * 1024 ** 2)]).toEqual([
      '12 B',
      '1.5 KB',
      '20 MB',
    ])
    expect([cost(null), cost(0.001), cost(0.126)]).toEqual([
      'Not known for this model',
      'Under 0.01 USD',
      'About 0.13 USD',
    ])
  })
})

describe('snooze choices', () => {
  it('only offers times that are still ahead', () => {
    for (let day = 14; day <= 20; day++)
      for (const hour of [1, 9, 14, 17, 23]) {
        const now = at(2026, 12, day, hour)
        const choices = snoozeChoices(now)
        expect(choices.length).toBeGreaterThan(1)
        expect(choices.every((c) => c.at > now)).toBe(true)
      }
  })
  it('means the coming Monday by next week, also on a Monday', () => {
    const monday = at(2026, 12, 14, 7)
    const next = snoozeChoices(monday).find((c) => c.label === 'Next week')!
    expect(new Date(next.at).getDate()).toBe(21)
  })
  it('drops this evening late in the day', () => {
    expect(snoozeChoices(at(2026, 12, 16, 17)).map((c) => c.label)).not.toContain('This evening')
  })
  it('writes local time for the date field', () => {
    expect(localInput(at(2026, 12, 16, 9))).toBe('2026-12-16T09:00')
  })
})

describe('key reader', () => {
  const setup = (blocked = false) => {
    const run = vi.fn()
    const read = createKeyReader(run, () => blocked)
    const press = (key: string, init: KeyboardEventInit = {}, target: Element = document.body) => {
      const e = new KeyboardEvent('keydown', { key, cancelable: true, bubbles: true, ...init })
      target.addEventListener('keydown', (x) => read(x as KeyboardEvent), { once: true })
      target.dispatchEvent(e)
    }
    return { run, press }
  }
  it('runs single keys, sequences and modifier keys', () => {
    const { run, press } = setup()
    press('e')
    press('g')
    press('i')
    press('k', { ctrlKey: true })
    expect(run.mock.calls.map((c) => c[0])).toEqual(['archive', 'goInbox', 'palette'])
  })
  it('stays quiet while typing, and while a dialog is open', () => {
    const typing = setup()
    const input = document.body.appendChild(document.createElement('input'))
    typing.press('e', {}, input)
    expect(typing.run).not.toHaveBeenCalled()
    const blocked = setup(true)
    blocked.press('e')
    blocked.press(',', { ctrlKey: true })
    expect(blocked.run).not.toHaveBeenCalled()
  })
  it('leaves browser shortcuts such as Ctrl+E alone', () => {
    const { run, press } = setup()
    press('e', { ctrlKey: true })
    press('e', { altKey: true })
    expect(run).not.toHaveBeenCalled()
  })
  it('never gives two commands the same keys', () => {
    const keys = Object.values(COMMANDS).flatMap((c) => ('keys' in c ? [c.keys] : []))
    expect(new Set(keys).size).toBe(keys.length)
    expect(keyParts('Mod+K')).toEqual(['Ctrl', 'K'])
  })
})

describe('errors', () => {
  it('keeps errors from Rust and wraps anything else', () => {
    const known = { code: 'offline', message: 'No connection.', retryable: true }
    expect(toAppError(known)).toBe(known)
    expect(toAppError(new Error('boom')).message).toBe('boom')
    expect(toAppError('').message).toBe('Something went wrong.')
  })
})

describe('email address links', () => {
  it('reads the address, subject and text', () => {
    expect(
      readMailto('mailto:a%2Bb@c.example,d@e.example?Subject=Hi%20there&body=1%0D%0A2'),
    ).toEqual({
      to: [
        { name: null, email: 'a+b@c.example' },
        { name: null, email: 'd@e.example' },
      ],
      subject: 'Hi there',
      body: '1\n2',
    })
  })
  it('survives broken links and leaves hidden copies out', () => {
    expect(readMailto('mailto:100%@c.example?bcc=spy@evil.example')).toEqual({
      to: [{ name: null, email: '100%@c.example' }],
      subject: '',
      body: '',
    })
    expect(readMailto('mailto:?subject=a%0D%0ABcc: x')!.subject).toBe('a Bcc: x')
    expect(readMailto('https://a.example')).toBeNull()
  })
})
