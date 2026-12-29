import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Backend } from '@/lib/api'
import { click, control, settle, start, text } from './helpers'

/** A mailbox that opens when the test says so. */
function slow() {
  let finish = () => {}
  let fail: (error: unknown) => void = () => {}
  const openMail = vi.fn(
    () =>
      new Promise<void>((done, stop) => {
        finish = done
        fail = stop
      }),
  )
  return { openMail, finish: () => finish(), fail: (error: unknown) => fail(error) }
}

describe('opening the mail', () => {
  // Time still passes by itself, as the helpers wait for it.
  beforeEach(() => void vi.useFakeTimers({ shouldAdvanceTime: true }))
  afterEach(() => void vi.useRealTimers())

  it('asks for nothing else before the mail is open', async () => {
    const mail = slow()
    const early: string[] = []
    const watched = ['settings', 'accounts', 'aiProviders', 'drafts', 'on'] as const
    const { api } = await start({ openMail: mail.openMail })
    for (const name of watched) {
      const call = api[name] as (...args: unknown[]) => unknown
      const spy = (...args: unknown[]) => (early.push(name), call(...args))
      Object.assign(api, { [name]: spy } as Partial<Backend>)
    }
    await settle()
    expect(early).toEqual([])
    mail.finish()
    await settle()
    expect(early).toEqual(expect.arrayContaining([...watched]))
    expect(mail.openMail).toHaveBeenCalledOnce()
    expect(text()).toContain('Inbox')
  })

  it('says what it is doing after a second, and not before', async () => {
    const mail = slow()
    await start({ openMail: mail.openMail })
    const status = document.querySelector('[role=status]')!
    vi.advanceTimersByTime(700)
    await settle()
    expect(text().trim()).toBe('')
    vi.advanceTimersByTime(400)
    await settle()
    // The same element, or a screen reader would not announce it.
    expect(document.querySelector('[role=status]')).toBe(status)
    expect(status.textContent).toBe('Opening your mail')
    mail.finish()
    await settle()
    expect(text()).not.toContain('Opening your mail')
  })
})

describe('mail that cannot be opened', () => {
  const failing = (code: string, message: string) =>
    vi.fn<() => Promise<void>>().mockRejectedValueOnce({ code, message, retryable: true })
  const buttons = () => [...document.querySelectorAll('button')].map((b) => b.textContent?.trim())
  const title = () => document.querySelector('h1')?.textContent?.trim()

  it.each([
    ['database_newer', 'Sortwren could not open your mail', ['Try again']],
    ['database_locked', 'Sortwren could not unlock your mail', ['Try again']],
    ['database_key_missing', 'The key to your mail is missing', ['Try again', 'Start over']],
    ['database_corrupt', 'Your mail file is damaged', ['Try again', 'Start over']],
    ['disk_full', 'Sortwren could not open your mail', ['Try again']],
    ['unexpected', 'Sortwren could not open your mail', ['Try again']],
  ])('says what happened for %s', async (code, heading, choices) => {
    await start({ openMail: failing(code, 'What the app found.') })
    expect(title()).toBe(heading)
    expect(text()).toContain('What the app found.')
    expect(text()).toContain('Mail at your provider is not affected.')
    expect(buttons()).toEqual([...choices, 'Check for updates'])
  })

  it('shows where a damaged file is, and only then', async () => {
    const dataInfo = async () => ({ path: '/made/up/mail.db', bytes: 1, version: '0.1.0' })
    const { app } = await start({ dataInfo, openMail: failing('database_corrupt', 'Broken.') })
    expect(text()).toContain('/made/up/mail.db')
    app.unmount()
    await start({ dataInfo, openMail: failing('database_locked', 'Locked.') })
    expect(text()).not.toContain('/made/up/mail.db')
  })

  it('opens the mail once the cause is gone', async () => {
    const openMail = failing('database_locked', 'Locked.')
      .mockRejectedValueOnce({ code: 'disk_full', message: 'Full.', retryable: true })
      .mockResolvedValue(undefined)
    await start({ openMail })
    await click('Try again')
    expect(title()).toBe('Sortwren could not open your mail')
    expect(text()).not.toContain('Locked.')
    await click('Try again')
    expect(document.querySelector('h1')?.textContent).not.toContain('could not')
    expect(text()).toContain('Inbox')
    expect(openMail).toHaveBeenCalledTimes(3)
  })

  it('takes the focus, so that it is read out and one key away from trying again', async () => {
    const openMail = failing('database_locked', 'Locked.').mockRejectedValueOnce({
      code: 'database_locked',
      message: 'Still locked.',
      retryable: true,
    })
    await start({ openMail })
    const screen = document.querySelector('main')!
    expect(document.activeElement).toBe(screen)
    const named = document.getElementById(screen.getAttribute('aria-labelledby')!)
    expect(named?.textContent?.trim()).toBe('Sortwren could not unlock your mail')
    ;(control('Try again').element as HTMLElement).focus()
    await click('Try again')
    expect(text()).toContain('Still locked.')
    expect(document.activeElement).toBe(document.querySelector('main'))
  })

  it('covers a failure after opening too', async () => {
    const settings = async () => {
      throw { code: 'stored_data', message: 'A saved record could not be read.', retryable: false }
    }
    await start({ settings })
    expect(title()).toBe('Sortwren could not open your mail')
    expect(text()).toContain('A saved record could not be read.')
  })

  it('asks before it starts over, and says what is lost', async () => {
    const startOver = vi.fn(async () => {})
    const openMail = failing('database_key_missing', 'No key.')
    await start({ openMail, startOver }, { empty: true })
    const button = control('Start over').element as HTMLElement
    button.focus()
    await click('Start over')
    const dialog = document.querySelector('dialog')!
    expect(dialog.querySelector('h2')?.textContent).toBe('Start with an empty mailbox?')
    expect(dialog.textContent).toMatch(/sets the file aside/)
    expect(dialog.textContent).toMatch(/drafts, messages waiting to be sent, categories you chose/)
    await click('Go back', dialog)
    expect(document.querySelector('dialog')).toBeNull()
    expect(document.activeElement).toBe(button)
    expect(startOver).not.toHaveBeenCalled()

    await click('Start over')
    await click('Start over', document.querySelector('dialog')!)
    expect(startOver).toHaveBeenCalledOnce()
    expect(openMail).toHaveBeenCalledOnce()
    // The first run, with the focus where an address goes.
    expect(title()).toBe('All your email, sorted on your own computer')
    expect(document.querySelector('dialog')).toBeNull()
  })

  it('says why it could not start over', async () => {
    const startOver = async () => {
      throw { code: 'disk_full', message: 'There is no disk space left.', retryable: true }
    }
    await start({ openMail: failing('database_corrupt', 'Broken.'), startOver })
    await click('Start over')
    await click('Start over', document.querySelector('dialog')!)
    expect(title()).toBe('Sortwren could not open your mail')
    expect(text()).toContain('There is no disk space left.')
    expect(buttons()).toEqual(['Try again', 'Check for updates'])
  })
})
