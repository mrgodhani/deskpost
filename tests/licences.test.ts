import { beforeEach, describe, expect, it, vi } from 'vitest'
import { useUi } from '@/stores/ui'
import { click, control, fill, region, settle, start, text } from './helpers'

const made = vi.hoisted(() => ({
  list: null as unknown,
  get default() {
    if (this.list === 'broken') throw new Error('broken')
    return this.list
  },
}))
vi.mock('virtual:licences', () => made)

const entry = (name: string, more = {}) => ({
  name,
  version: '1.0.0',
  licence: 'MIT',
  systems: ['macOS', 'Linux'],
  source: `https://example.org/${name}`,
  notes: [],
  statements: [],
  texts: [0],
  ...more,
})
const list = {
  texts: ['Copyright (c) 2020 Ann\n\n<b>https://example.org/terms</b>', 'A second text'],
  entries: [
    entry('Apple tree'),
    entry('pear', {
      offered: 'MIT OR Apache-2.0',
      notes: ['The package contains no copyright line.'],
      statements: ['Copyright 2011 Bob'],
      texts: [0, 1],
    }),
    entry('pear', { version: '2.0.0' }),
  ],
}
const dialog = () => document.querySelector('dialog')!
const rows = () =>
  [...dialog().querySelectorAll('li button')].map((b) => b.textContent!.replace(/\s+/g, ' ').trim())

async function about(replace = {}) {
  await start(replace)
  const ui = useUi()
  ui.screen = 'settings'
  ui.section = 'about'
  await settle()
}
async function open() {
  await about()
  await click('Licences of other software')
}

describe('About', () => {
  it('says whose it is and under which licence, and shows the text', async () => {
    await about()
    expect(text()).toContain(
      'Sortwren is free and open-source software under the MIT licence. Copyright (c) 2026 Meet Godhani.',
    )
    await click('Read the licence')
    expect(dialog().textContent).toContain('Permission is hereby granted, free of charge')
  })
  it('opens the source code in the browser', async () => {
    const openExternal = vi.fn().mockResolvedValue(undefined)
    await about({ openExternal })
    await click('Open the source code')
    expect(openExternal).toHaveBeenCalledWith('https://github.com/mrgodhani/sortwren')
  })
})

describe('the licences of other software', () => {
  beforeEach(() => void (made.list = list))

  it('lists every part, also two versions of one', async () => {
    await open()
    expect(rows()).toEqual(['Apple tree 1.0.0 MIT', 'pear 1.0.0 MIT', 'pear 2.0.0 MIT'])
    expect(document.activeElement).toBe(control('Search by name').element)
    expect(dialog().textContent).toContain('3 parts. Not every part is in every version')
  })
  it('finds a part by its name', async () => {
    await open()
    await fill('Search by name', ' APPLE ')
    expect(rows()).toEqual(['Apple tree 1.0.0 MIT'])
    expect(dialog().querySelector('[role=status]')!.textContent).toBe('1 of 3 parts')
    await fill('Search by name', 'plum')
    expect(rows()).toEqual([])
    expect(dialog().textContent).toContain('No part has this name.')
  })
  it('shows all that belongs to a part, and texts as they are', async () => {
    await open()
    await click(/^pear 1\.0\.0/)
    const page = region('pear 1.0.0')
    for (const part of [
      'chosen from MIT OR Apache-2.0',
      'macOS, Linux',
      'https://example.org/pear',
      'The package contains no copyright line.',
      '<b>https://example.org/terms</b>',
      'A second text',
      'Copyright 2011 Bob',
    ])
      expect(page.textContent).toContain(part)
    expect(page.querySelector('a, b')).toBeNull()
  })
  it('takes the focus into a part and back to its row', async () => {
    await open()
    await fill('Search by name', 'pear')
    const row = control(/^pear 2\.0\.0/).element
    await click(/^pear 2\.0\.0/)
    expect(document.activeElement).toBe(region('pear 2.0.0'))
    await click('Back to the list')
    expect(document.activeElement).toBe(row)
    expect((control('Search by name').element as HTMLInputElement).value).toBe('pear')
  })
  it('says that a development build has no list', async () => {
    made.list = null
    await open()
    expect(dialog().textContent).toContain('This is a development build.')
  })
  it('says so when the list cannot be loaded', async () => {
    made.list = 'broken'
    await open()
    expect(dialog().textContent).toContain('The list could not be loaded')
  })
})
